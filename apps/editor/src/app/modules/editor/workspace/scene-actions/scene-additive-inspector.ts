import {Component, computed, effect, inject, input, signal, untracked} from '@angular/core';
import type {SceneId} from '../../../../core/editor/editor.models';
import {type AdditiveEditorScenes, EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {SceneSwitchService} from './scene-switch.service';

@Component({
    selector: 'editor-scene-additive-inspector',
    imports: [EditorSearchPicker],
    templateUrl: './scene-additive-inspector.html',
    styleUrl: './scene-additive-inspector.scss',
})
export class SceneAdditiveInspector {
    readonly editable = input.required<boolean>();
    private readonly editor = inject(EditorService);
    private readonly switcher = inject(SceneSwitchService);
    private readonly viewport = inject(ViewportEditorService);
    protected readonly active = computed(() => this.editor.snapshot()?.active_scene_id ?? null);
    protected readonly preview = computed(() => this.viewport.state()?.additive_preview);
    protected readonly membership = signal<AdditiveEditorScenes | null>(null);
    protected readonly pending = signal(false);
    protected readonly failure = signal<string | null>(null);
    protected readonly status = signal<string | null>(null);
    protected readonly selection = computed(() => this.editor.snapshot()?.selection ?? []);
    protected readonly selected = signal<SceneId | null>(null);
    protected readonly ready = computed(() =>
        this.editable() && !this.pending() && this.membership() !== null && this.switcher.canSwitch());
    private readonly scenePaths = computed(() => {
        const scenes = this.editor.snapshot()?.scenes ?? [];
        return new Map(scenes.map(scene => [scene.id, scene.asset_path]));
    });
    protected readonly rows = computed(() => {
        const paths = this.scenePaths();
        return (this.membership()?.scene_ids ?? []).flatMap(id => {
            const path = paths.get(id);
            return path === undefined ? [] : [{id, path}];
        });
    });
    protected readonly options = computed(() => {
        const included = new Set(this.membership()?.scene_ids ?? []);
        return Array.from(this.scenePaths()).filter(([id]) => !included.has(id))
            .map(([id, path]) => ({id, label: path}))
            .sort((left, right) => left.label.localeCompare(right.label));
    });
    protected readonly runtimeScene = signal<SceneId | null>(null);
    protected readonly runtimeOptions = computed(() => {
        const world = this.active();
        const paths = this.scenePaths();
        return (this.editor.snapshot()?.project?.world_regions ?? []).filter(region => region.world === world)
            .flatMap(({scene}) => {
                const path = paths.get(scene);
                return path === undefined ? [] : [{id: scene, label: path}];
            }).sort((left, right) => left.label.localeCompare(right.label));
    });
    protected readonly runtimeSelection = computed(() => this.runtimeOptions().filter(({id}) => id === this.runtimeScene()));
    protected readonly runtimeControl = computed(() => this.editor.snapshot()?.project?.region_controls?.find(
        ({scene}) => scene === this.runtimeScene(),
    ));
    protected readonly canAdd = computed(() => {
        const membership = this.membership();
        return this.ready() && !!membership && this.rows().length < membership.max_scenes && this.options().length > 0;
    });

    constructor() {
        effect(onCleanup => {
            const generation = this.editor.workspaceGeneration();
            this.membership.set(null);
            this.failure.set(null);
            this.status.set(null);
            this.selected.set(null);
            this.runtimeScene.set(null);
            if (this.active() === null) return;
            let current = true;
            onCleanup(() => current = false);
            // Queue bookkeeping is incidental to this read, so an enqueue or
            // completion must not trigger another membership request.
            void untracked(() => this.editor.additiveScenes(generation)).then(membership => {
                if (current && this.editor.workspaceGeneration() === generation) this.membership.set(membership);
            }).catch((error: unknown) => {
                if (current && this.editor.workspaceGeneration() === generation) this.failure.set(this.message(error));
            });
        });
    }

    protected async add(): Promise<void> {
        const selected = this.selected();
        if (!this.canAdd() || !selected || !this.options().some(option => option.id === selected)) return;
        if (await this.setVisibility(selected, true)) this.selected.set(null);
    }

    protected async remove(id: SceneId): Promise<void> {
        if (this.ready() && id !== this.active()) await this.setVisibility(id, false);
    }

    protected async edit(id: SceneId): Promise<void> {
        if (this.ready()) await this.switcher.request(id);
    }

    protected async moveSelection(id: SceneId): Promise<void> {
        const snapshot = this.editor.snapshot();
        const keys = this.selection();
        if (!this.ready() || !snapshot || !keys.length || id === snapshot.active_scene_id) return;
        const generation = this.editor.workspaceGeneration();
        this.pending.set(true);
        this.failure.set(null);
        this.status.set(null);
        try {
            await this.editor.execute({type: 'move_scene_objects', scene_id: id, keys}, generation, snapshot.revision);
            if (this.editor.workspaceGeneration() === generation) this.status.set('Moved selection. Save All to save both scenes.');
        } catch (error) {
            if (this.editor.workspaceGeneration() === generation) this.failure.set(this.message(error));
        } finally {
            this.pending.set(false);
        }
    }

    protected async saveRuntimeControl(scene: SceneId, actions?: {load: string; unload: string}): Promise<void> {
        const snapshot = this.editor.snapshot();
        if (!this.ready() || !snapshot || this.runtimeScene() !== scene || !this.runtimeSelection().length) return;
        const generation = this.editor.workspaceGeneration();
        const controls = (snapshot.project.region_controls ?? []).filter(control => control.scene !== scene);
        if (actions) controls.push({scene, load_action: actions.load.trim(), unload_action: actions.unload.trim()});
        this.pending.set(true);
        this.failure.set(null);
        this.status.set(null);
        try {
            await this.editor.execute({type: 'set_project', project: {...snapshot.project, region_controls: controls}}, generation, snapshot.revision);
            if (this.editor.workspaceGeneration() === generation) this.status.set('Runtime controls updated. Save All to save the project.');
        } catch (error) {
            if (this.editor.workspaceGeneration() === generation) this.failure.set(this.message(error));
        } finally {
            this.pending.set(false);
        }
    }

    private async setVisibility(id: SceneId, visible: boolean): Promise<boolean> {
        const snapshot = this.editor.snapshot();
        if (!snapshot || this.pending()) return false;
        const generation = this.editor.workspaceGeneration();
        this.failure.set(null);
        this.status.set(null);
        this.pending.set(true);
        try {
            const membership = await this.editor.setAdditiveScene(id, visible, generation, snapshot.revision);
            if (this.editor.workspaceGeneration() !== generation) return false;
            this.membership.set(membership);
            return true;
        } catch (error) {
            if (this.editor.workspaceGeneration() === generation) this.failure.set(this.message(error));
            return false;
        } finally {
            this.pending.set(false);
        }
    }

    private message(error: unknown): string {
        return error instanceof Error ? error.message : String(error);
    }
}
