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
    private scope?: {readonly generation: number; readonly scene: SceneId};
    protected readonly active = computed(() => this.editor.snapshot()?.active_scene_id ?? null);
    protected readonly preview = computed(() => this.viewport.state()?.additive_preview);
    private readonly membership = signal<AdditiveEditorScenes | null>(null);
    private readonly pending = signal(false);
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
            const scene = this.active();
            this.pending.set(false);
            this.membership.set(null);
            this.failure.set(null);
            this.status.set(null);
            this.selected.set(null);
            this.runtimeScene.set(null);
            if (scene === null) return;
            this.scope = {generation, scene};
            onCleanup(() => this.scope = undefined);
            // Queue bookkeeping is incidental to this read, so an enqueue or
            // completion must not trigger another membership request.
            void untracked(() => this.runRequest(
                owner => this.editor.additiveScenes(owner),
                membership => this.membership.set(membership),
            ));
        });
    }

    protected async add(): Promise<void> {
        const selected = this.selected();
        if (!this.canAdd() || !selected || !this.options().some(option => option.id === selected)) return;
        await this.setVisibility(selected, true);
    }

    protected async remove(id: SceneId): Promise<void> {
        if (this.ready() && id !== this.active()) await this.setVisibility(id, false);
    }

    protected async edit(id: SceneId): Promise<void> {
        if (this.ready()) await this.switcher.request(id);
    }

    protected async moveSelection(id: SceneId): Promise<void> {
        const keys = this.selection();
        if (!this.ready() || !keys.length || id === this.active()) return;
        await this.runRequest(
            (generation, revision) => this.editor.execute({type: 'move_scene_objects', scene_id: id, keys}, generation, revision),
            () => this.status.set('Moved selection. Save All to save both scenes.'),
        );
    }

    protected async saveRuntimeControl(scene: SceneId, actions?: {load: string; unload: string}): Promise<void> {
        const snapshot = this.editor.snapshot();
        if (!this.ready() || !snapshot || this.runtimeScene() !== scene || !this.runtimeSelection().length) return;
        const controls = (snapshot.project.region_controls ?? []).filter(control => control.scene !== scene);
        if (actions) controls.push({scene, load_action: actions.load.trim(), unload_action: actions.unload.trim()});
        const project = {...snapshot.project, region_controls: controls};
        await this.runRequest(
            (generation, revision) => this.editor.execute({type: 'set_project', project}, generation, revision),
            () => this.status.set('Runtime controls updated. Save All to save the project.'),
        );
    }

    private setVisibility(id: SceneId, visible: boolean): Promise<void> {
        return this.runRequest(
            (generation, revision) => this.editor.setAdditiveScene(id, visible, generation, revision),
            membership => {
                this.membership.set(membership);
                if (visible) this.selected.set(null);
            },
        );
    }

    private async runRequest<T>(
        request: (generation: number, revision: number) => Promise<T>,
        accept: (result: T) => void,
    ): Promise<void> {
        const scope = this.scope;
        const snapshot = this.editor.snapshot();
        if (!scope || !snapshot || this.pending()) return;
        // Reopening the same scene creates a new scope. A late reply must never
        // release another request's pending state or replace its result.
        const current = () => this.scope === scope && this.editor.workspaceGeneration() === scope.generation &&
            this.active() === scope.scene;
        if (!current()) return;
        this.failure.set(null);
        this.status.set(null);
        this.pending.set(true);
        try {
            const result = await request(scope.generation, snapshot.revision);
            if (current()) accept(result);
        } catch (error) {
            if (current()) this.failure.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.pending.set(false);
        }
    }
}
