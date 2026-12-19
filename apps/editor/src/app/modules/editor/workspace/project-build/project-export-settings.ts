import {Component, computed, effect, inject, input, signal} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import type {ProjectExportConfig, RuntimeExportFile} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {SceneEditingService} from '../scene-editing.service';

@Component({
    selector: 'editor-project-export-settings',
    imports: [EditorDialog],
    templateUrl: './project-export-settings.html',
    styleUrl: './project-export-settings.scss',
})
export class ProjectExportSettings {
    readonly opening = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly viewport = inject(ViewportEditorService);
    private generation = -1;
    private readonly baseline = signal<ProjectExportConfig | null>(null);
    protected readonly open = signal(false);
    protected readonly host = signal('');
    protected readonly files = signal<readonly RuntimeExportFile[]>([]);
    protected readonly pending = signal(false);
    protected readonly error = signal<string | null>(null);
    protected readonly config = {width: '38rem'};
    protected readonly canBrowse = computed(() => this.editor.nativeAvailable && !!this.viewport.state()?.workspace_generation);
    protected readonly changed = computed(() => JSON.stringify(this.exportConfig()) !== JSON.stringify(this.baseline()));
    readonly canShow = computed(() => this.editor.nativeAvailable && !!this.editor.snapshot() && !this.opening() && !this.pending() && this.editing.ready());

    constructor() {
        effect(() => {
            if (this.open() && !this.current()) this.open.set(false);
        });
    }

    show(): boolean {
        if (!this.canShow()) return false;
        const snapshot = this.editor.snapshot();
        if (!snapshot) return false;
        this.generation = this.editor.workspaceGeneration();
        const config = snapshot.project.export;
        this.host.set(config?.host ?? '');
        this.files.set(config?.runtime_files ?? []);
        this.baseline.set(this.exportConfig());
        this.error.set(null);
        this.open.set(true);
        return true;
    }

    canLeaveProject(): boolean {
        if (!this.open()) return true;
        if (this.pending() || this.changed()) {
            this.error.set('Apply or cancel export settings before leaving the project.');
            return false;
        }
        this.open.set(false);
        return true;
    }

    protected async browse(host: boolean): Promise<void> {
        const nativeGeneration = this.viewport.state()?.workspace_generation;
        const generation = this.generation;
        if (!this.open() || !this.current() || !nativeGeneration || this.pending()) return;
        this.pending.set(true);
        this.error.set(null);
        try {
            const path = await invoke<string | null>('editor_choose_export_file', {expectedGeneration: nativeGeneration, host});
            if (!path || generation !== this.generation || !this.current() || !this.open()) return;
            if (host) this.host.set(path);
            else this.files.update(files => [...files, {source: path, destination: path.split('/').at(-1) ?? path}]);
        } catch (error) {
            if (this.current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.pending.set(false);
        }
    }

    protected editFile(index: number, field: keyof RuntimeExportFile, value: string): void {
        this.files.update(files => files.map((file, i) => i === index ? {...file, [field]: value} : file));
    }

    protected removeFile(index: number): void {
        this.files.update(files => files.filter((_, i) => i !== index));
    }

    protected addFile(): void {
        this.files.update(files => [...files, {source: '', destination: ''}]);
    }

    protected async apply(): Promise<void> {
        if (!this.open() || !this.current() || this.pending() || this.opening() || !this.changed()) return;
        const config = this.exportConfig();
        this.pending.set(true);
        this.error.set(null);
        try {
            const applied = await this.editing.withCommittedEdit(async () => {
                const snapshot = this.editor.snapshot();
                if (!snapshot || !this.current()) return;
                const previous = snapshot.project.export;
                const normalized = previous?.host || previous?.runtime_files?.length ?
                    {host: previous.host ?? null, runtime_files: previous.runtime_files ?? []} : null;
                if (JSON.stringify(normalized) !== JSON.stringify(this.baseline()))
                    throw new Error('Export settings changed. Reopen the dialog to review the latest values.');
                await this.editor.execute({type: 'set_project', project: {...snapshot.project, export: config}},
                    this.generation, snapshot.revision);
                if (this.current()) this.open.set(false);
            });
            if (!applied && this.current()) this.error.set(this.editing.error() ?? 'Could not apply export settings.');
        } finally {
            this.pending.set(false);
        }
    }

    private exportConfig(): ProjectExportConfig | null {
        const host = this.host() || null;
        const runtime_files = this.files();
        return host || runtime_files.length ? {host, runtime_files} : null;
    }

    private current(): boolean {
        return this.generation === this.editor.workspaceGeneration() && this.editor.snapshot()?.mode === 'edit';
    }
}
