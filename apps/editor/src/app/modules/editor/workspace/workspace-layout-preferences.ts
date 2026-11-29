import {computed, effect, inject, Injectable, linkedSignal, signal, type Signal} from '@angular/core';
import {isConfigObject} from '../../../shared/models/config.model';
import {EditorComponentService} from '../../../shared/services/editor-component.service';
import {EditorService} from '../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../core/editor/viewport-editor.service';
import {
    readWorkspaceLayoutScope, WORKSPACE_LAYOUT_SCOPE, type WorkspaceLayoutScope,
} from '../../../shared/services/layout-preferences-storage';

function workspaceLayoutScope(): Signal<WorkspaceLayoutScope> {
    const editor = inject(EditorService);
    const viewport = inject(ViewportEditorService);
    const hasWorkspace = computed(() => editor.snapshot() != null);
    const nativeGeneration = computed(() => viewport.state()?.workspace_generation ?? null);
    const resolved = signal<{local: number; native: number; scope: string | false} | null>(null);

    effect(onCleanup => {
        const local = editor.workspaceGeneration();
        const native = nativeGeneration();
        if (!editor.nativeAvailable || !hasWorkspace() || native === null) return;
        let active = true;
        onCleanup(() => { active = false; });
        void readWorkspaceLayoutScope(native).then(
            scope => { if (active) resolved.set({local, native, scope}); },
            () => { if (active) resolved.set({local, native, scope: false}); },
        );
    });

    return computed(() => {
        if (!editor.nativeAvailable || !hasWorkspace()) return null;
        const native = nativeGeneration();
        if (native === null) return false;
        const result = resolved();
        return result?.local === editor.workspaceGeneration() && result.native === native
            ? result.scope
            : undefined;
    });
}

export const WORKSPACE_LAYOUT_SCOPE_PROVIDER = {
    provide: WORKSPACE_LAYOUT_SCOPE,
    useFactory: workspaceLayoutScope,
};

export const WORKSPACE_LAYOUTS = [
    {id: 'build', label: 'Build'},
    {id: 'playtest', label: 'Playtest'},
    {id: 'focus', label: 'Focus'},
] as const;

export type WorkspaceLayoutPreset = typeof WORKSPACE_LAYOUTS[number]['id'];
type WorkspaceDock = 'hierarchy' | 'details' | 'assets';

@Injectable()
export class WorkspaceLayoutPreferences {
    private readonly editor = inject(EditorService);
    private readonly component = inject(EditorComponentService);
    private readonly config = signal<{preset?: WorkspaceLayoutPreset}>({preset: 'build'});
    readonly preset = computed<WorkspaceLayoutPreset>(() => this.config().preset ?? 'build');
    readonly compact = signal(false);

    private readonly presetContext = computed(() => [this.editor.workspaceGeneration(), this.preset()] as const);
    private readonly overrides = linkedSignal({
        source: this.presetContext,
        computation: (): Partial<Record<WorkspaceDock, boolean>> => ({}),
    });
    private readonly preferredSide = linkedSignal({
        source: this.presetContext,
        computation: ([, preset]): 'hierarchy' | 'details' => preset === 'playtest' ? 'details' : 'hierarchy',
    });
    private readonly docks = computed<Record<WorkspaceDock, boolean>>(() => {
        const docks = {
            hierarchy: this.preset() === 'build',
            details: this.preset() !== 'focus' && (!this.compact() || this.preset() === 'playtest'),
            assets: this.preset() === 'build',
            ...this.overrides(),
        };
        if (this.compact() && docks.hierarchy && docks.details) {
            const otherSide = this.preferredSide() === 'hierarchy' ? 'details' : 'hierarchy';
            return {...docks, [otherSide]: false};
        }
        return docks;
    });
    readonly hierarchy = computed(() => this.docks().hierarchy);
    readonly details = computed(() => this.docks().details);
    readonly assets = computed(() => this.docks().assets);

    constructor() {
        this.component.connectConfig(() => 'editor.workspace-view', this.config, {preset: 'build'}, value => {
            if (!isConfigObject(value)) return {};
            const layout = WORKSPACE_LAYOUTS.find(layout => layout.id === value['preset']);
            return layout ? {preset: layout.id} : {};
        });
    }

    select(preset: WorkspaceLayoutPreset): void {
        this.overrides.set({});
        this.preferredSide.set(preset === 'playtest' ? 'details' : 'hierarchy');
        this.config.set({preset});
    }

    show(dock: WorkspaceDock): void {
        this.setDock(dock, true);
    }

    toggle(dock: WorkspaceDock): void {
        this.setDock(dock, !this.docks()[dock]);
    }

    private setDock(dock: WorkspaceDock, visible: boolean): void {
        if (visible && dock !== 'assets') this.preferredSide.set(dock);
        this.overrides.update(overrides => ({...overrides, [dock]: visible}));
    }
}
