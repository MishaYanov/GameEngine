import {
    afterNextRender,
    Component,
    computed,
    DestroyRef,
    effect,
    ElementRef,
    inject,
    Injector,
    input,
    signal,
    viewChild
} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import {CommandBuilder, type MaterialOverride, type SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {EditorGraph} from '../../../../shared/components/graph/graph';
import {createGraphNode, emptyGraph, type GraphDocument, type GraphNodeKind} from '../../../../shared/components/graph/graph.models';
import type {InspectorSubject} from '../inspector-panel/inspector-subject';
import {SceneEditingService} from '../scene-editing.service';
import {linearColorToHex} from '../scene-actions/linear-color-field';
import {WorkspaceDraftReview} from '../workspace-draft-review';

type MaterialGraphTarget = {
    readonly generation: number;
    readonly scene: string;
    readonly sceneRevision: number;
    readonly key: string;
    readonly name: string;
    readonly material: MaterialOverride | null;
    readonly initial: GraphDocument;
};

const NODE_KINDS: readonly GraphNodeKind[] = ['shader.color', 'value', 'shader.multiply', 'shader.output'];

@Component({
    selector: 'editor-material-graph',
    imports: [EditorDialog, EditorGraph],
    templateUrl: './material-graph-dialog.html',
    host: {'(keydown)': 'handleSaveShortcut($event)'},
    styles: [
        'editor-graph {display: block; height: min(29rem, 58dvh)}',
        '.material-preview {display: flex; align-items: center; gap: var(--space-2); margin-block: var(--space-2)}',
        '.material-swatch {inline-size: 2.5rem; block-size: 1.5rem; border: var(--border-width) solid var(--color-pane-edge); border-radius: var(--radius-sm)}',
        '.discard-review {padding: var(--space-3); border: var(--border-width) solid var(--color-pane-edge); border-radius: var(--radius-sm)}',
        '.discard-review p {margin: 0 0 var(--space-3)}',
        '.discard-actions {display: flex; flex-wrap: wrap; gap: var(--space-2)}',
    ],
})
export class MaterialGraphDialog {
    readonly entity = input.required<SceneEntity | null>();
    readonly subject = input.required<InspectorSubject | null>();
    readonly editable = input.required<boolean>();
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly drafts = inject(WorkspaceDraftReview, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly injector = inject(Injector);
    private readonly keepEditingButton = viewChild<ElementRef<HTMLButtonElement>>('keepEditingButton');
    private readonly graphWorkspace = viewChild<ElementRef<HTMLElement>>('graphWorkspace');
    protected readonly target = signal<MaterialGraphTarget | null>(null);
    protected readonly graph = signal<GraphDocument>(emptyGraph());
    protected readonly opening = signal(false);
    protected readonly pending = signal(false);
    protected readonly error = signal<string | null>(null);
    protected readonly notice = signal('');
    protected readonly previewError = signal<string | null>(null);
    private readonly compiled = signal<{graph: GraphDocument; material: MaterialOverride} | null>(null);
    private previewInFlight = false;
    protected readonly colorPreview = computed(() => {
        const target = this.target();
        const graph = this.graph();
        const compiled = this.compiled();
        const color = compiled?.graph === graph ? compiled.material.base_color_factor : target?.material?.base_color_factor;
        if (compiled?.graph !== graph && target?.initial !== graph) return null;
        return color ? linearColorToHex(color[0], color[1], color[2]) : '#ffffff';
    });
    protected readonly confirmDiscard = signal(false);
    protected readonly nodeKinds = NODE_KINDS;
    protected readonly dialogConfig = {width: '60rem'};
    protected readonly canShow = computed(() => {
        const entity = this.entity();
        return this.editor.nativeAvailable && !!entity && entity.model_path !== '__no_mesh__' &&
            this.subject()?.access === 'scene-edit';
    });
    readonly dirty = computed(() => {
        const initial = this.target()?.initial;
        return !!initial && JSON.stringify(this.graph()) !== JSON.stringify(initial);
    });

    constructor() {
        const unregister = this.drafts?.registerSceneDraft({
            dirty: this.dirty,
            apply: () => this.applyForWorkspaceSave(),
            label: 'Material Graph',
        });
        if (unregister) this.lifetime.onDestroy(unregister);
        effect(() => {
            const target = this.target();
            if (target && !this.currentScope(target)) this.close();
        });
        effect(onCleanup => {
            const target = this.target();
            const graph = this.graph();
            if (!target || graph === target.initial) return;
            const job = setTimeout(() => void this.refreshPreview(target, graph), 160);
            onCleanup(() => clearTimeout(job));
        });
    }

    protected async show(): Promise<void> {
        if (!this.canShow() || !this.editable() || this.opening()) return;
        const key = this.entity()?.key;
        const reviewedScope = this.drafts?.capture();
        const capture = () => {
            const entity = this.entity();
            const snapshot = this.editor.snapshot();
            if (!this.canShow() || !snapshot || !entity || entity.key !== key ||
                snapshot.mode !== 'edit' || snapshot.selection.length !== 1 ||
                snapshot.selection[0] !== key) return;
            const material = entity.material ?? null;
            const initial = material?.source_graph ?? starterGraph(material);
            this.graph.set(initial);
            this.target.set({
                generation: this.editor.workspaceGeneration(),
                scene: snapshot.active_scene_id, sceneRevision: snapshot.scene_revision,
                key: entity.key, name: entity.name, material, initial,
            });
        };
        this.opening.set(true);
        this.error.set(null);
        this.notice.set('');
        this.previewError.set(null);
        try {
            if (this.drafts && reviewedScope) {
                const approved = await this.drafts.run(reviewedScope, async () => capture());
                if (!approved && this.drafts.current(reviewedScope) && this.entity()?.key === key) {
                    this.error.set('Finish or discard the current edit before opening Material Graph.');
                }
            } else capture();
        } catch (error) {
            this.error.set(diagnostic(error));
        } finally {
            this.opening.set(false);
        }
    }

    protected update(graph: GraphDocument): void {
        this.graph.set(graph);
        this.error.set(null);
        this.previewError.set(null);
        this.notice.set('');
    }

    protected reviewClose(): void {
        if (this.pending() || !this.dirty()) return;
        this.confirmDiscard.set(true);
        afterNextRender(() => this.keepEditingButton()?.nativeElement.focus(), {injector: this.injector});
    }

    protected keepEditing(): void {
        this.confirmDiscard.set(false);
        afterNextRender(() => this.graphWorkspace()?.nativeElement.focus(), {injector: this.injector});
    }

    protected close(): void {
        this.target.set(null);
        this.confirmDiscard.set(false);
        this.error.set(null);
        this.previewError.set(null);
        this.compiled.set(null);
        this.notice.set('');
    }

    protected apply(detach = false): Promise<boolean> {
        return this.publish(detach ? 'detach' : 'apply', true);
    }

    protected save(): Promise<boolean> {
        return this.publish('save', false);
    }

    applyForWorkspaceSave(): Promise<boolean> {
        return this.dirty() ? this.publish('apply', false) : Promise.resolve(true);
    }

    protected handleSaveShortcut(event: KeyboardEvent): void {
        if (!this.target() || event.defaultPrevented || event.isComposing || event.repeat ||
            event.ctrlKey === event.metaKey || event.altKey || event.shiftKey || event.code !== 'KeyS') return;
        event.preventDefault();
        event.stopPropagation();
        void this.save();
    }

    private async refreshPreview(target: MaterialGraphTarget, graph: GraphDocument): Promise<void> {
        if (this.lifetime.destroyed || this.previewInFlight || this.pending() ||
            this.target() !== target || this.graph() !== graph) return;
        this.previewInFlight = true;
        try {
            const material = await this.compile(graph);
            if (!this.lifetime.destroyed && this.target() === target && this.graph() === graph) this.compiled.set({graph, material});
        } catch (error) {
            if (!this.lifetime.destroyed && this.target() === target && this.graph() === graph) this.previewError.set(diagnostic(error));
        } finally {
            this.previewInFlight = false;
            const nextTarget = this.target();
            const nextGraph = this.graph();
            if (nextTarget && nextGraph !== graph && nextGraph !== nextTarget.initial) {
                void this.refreshPreview(nextTarget, nextGraph);
            }
        }
    }

    private compile(graph: GraphDocument): Promise<MaterialOverride> {
        const ready = this.compiled();
        return ready?.graph === graph ? Promise.resolve(ready.material) :
            invoke<MaterialOverride>('editor_compile_material_graph', {graph});
    }

    private async publish(action: 'apply' | 'save' | 'detach', close: boolean): Promise<boolean> {
        const target = this.target();
        if (!target || this.pending() || this.confirmDiscard()) return false;
        this.pending.set(true);
        this.error.set(null);
        this.notice.set('');
        let published = target;
        try {
            const graph = this.graph();
            const needsApply = action !== 'save' || this.dirty() || !target.material?.source_graph;
            const material = action === 'detach' && target.material
                ? {base_color_factor: target.material.base_color_factor}
                : needsApply ? await this.compile(graph) : target.material;
            if (!material || this.target() !== target) return false;
            const accepted = await this.editing.withCommittedEdit(async () => {
                const snapshot = this.editor.snapshot();
                if (this.target() !== target || !this.currentScope(target) || snapshot?.scene_revision !== target.sceneRevision) {
                    throw new Error('The scene changed. Reopen Material Graph to edit its current material.');
                }
                const [r, g, b] = material.base_color_factor;
                const nextMaterial: MaterialOverride = {
                    ...material,
                    base_color_factor: [r, g, b, target.material?.base_color_factor[3] ?? 1],
                    ...(target.material?.binding ? {binding: target.material.binding} : {}),
                    ...(target.material?.saturation !== undefined ? {saturation: target.material.saturation} : {}),
                    ...(target.material?.pbr ? {pbr: target.material.pbr} : {}),
                };
                const result = needsApply ? await this.editor.execute(CommandBuilder.material(target.key, nextMaterial),
                    target.generation, snapshot.revision) : snapshot;
                if (this.target() !== target || !this.currentScope(target)) return;
                if (!close) {
                    published = {...target, material: nextMaterial, sceneRevision: result.scene_revision, initial: graph};
                    this.target.set(published);
                }
                if (action === 'save') await this.editor.save(target.generation, result.revision);
            });
            if (this.target() !== published) return false;
            if (!accepted) {
                this.error.set(this.editing.error() ?? 'Finish the current edit before applying this material.');
                return false;
            }
            if (close) this.close();
            else this.notice.set(action === 'save' ? 'Scene saved' : 'Applied to the scene');
            return true;
        } catch (error) {
            if (this.target() === published) this.error.set(diagnostic(error));
            return false;
        } finally {
            this.pending.set(false);
        }
    }

    private currentScope(target: MaterialGraphTarget): boolean {
        const snapshot = this.editor.snapshot();
        return this.editor.workspaceGeneration() === target.generation &&
            snapshot?.mode === 'edit' && snapshot.active_scene_id === target.scene &&
            snapshot.selection.length === 1 && snapshot.selection[0] === target.key;
    }
}

function starterGraph(material: MaterialOverride | null): GraphDocument {
    const [red, green, blue] = material?.base_color_factor ?? [1, 1, 1, 1];
    return {
        ...emptyGraph('shader'),
        nodes: [
            {...createGraphNode('shader.color', 'color', {x: 24, y: 30}), values: {red, green, blue}},
            createGraphNode('shader.output', 'material', {x: 320, y: 30}),
        ],
        connections: [
            {id: 'base-color', from: {node: 'color', port: 'color'}, to: {node: 'material', port: 'color'}},
        ],
    };
}

function diagnostic(error: unknown): string {
    if (error instanceof Error) return error.message;
    if (typeof error === 'string') return error;
    if (error && typeof error === 'object' && 'message' in error && typeof error.message === 'string') {
        const node = 'node' in error && typeof error.node === 'string' ? error.node : null;
        const port = 'port' in error && typeof error.port === 'string' ? error.port : null;
        return node ? [node, port, error.message].filter(Boolean).join(' · ') : error.message;
    }
    return 'Material Graph could not be compiled.';
}
