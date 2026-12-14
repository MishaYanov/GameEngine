import {afterNextRender, Component, computed, DestroyRef, ElementRef, inject, Injector, signal} from '@angular/core';
import {
    canResolveAnimationSource,
    resolveAnimationClip,
    sameAnimationRevision
} from '../../../../core/editor/animation.models';
import {
    animatorChannelKey, type AnimatorClipRef, type AnimatorCondition, type AnimatorDocument, type AnimatorGraph, type AnimatorParameterSource,
    type AnimatorState, type AnimatorTransition,
} from '../../../../core/editor/animator.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {validGameActionId} from '../../../../core/game-input/game-input.models';
import {resolveEditorShortcut} from '../../../../core/editor/editor-keymap';
import {EditorGraph, type GraphCanvasEdit} from '../../../../shared/components/graph/graph';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {AnimatorAssets} from './animator-assets.service';
import {animatorDescendants} from './animator-actor-binding';
import {animatorCanvas, isTrigger} from './animator-draft';
import {AnimatorWorkspaceService} from './animator-workspace.service';

interface ClipChoice {
    readonly label: string;
    readonly clip: AnimatorClipRef;
}

@Component({
    selector: 'editor-animator-workspace',
    imports: [EditorGraph, EditorSearchPicker],
    templateUrl: './animator-workspace.html',
    styleUrl: './animator-workspace.scss',
    host: {'(keydown)': 'shortcut($event)'},
})
export class AnimatorWorkspace {
    protected readonly workspace = inject(AnimatorWorkspaceService);
    protected readonly assets = inject(AnimatorAssets);
    private readonly editor = inject(EditorService);
    private readonly element = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    private readonly injector = inject(Injector);
    private readonly lifetime = inject(DestroyRef);
    protected readonly canvas = computed(() => {
        const graph = this.workspace.graph();
        return graph ? animatorCanvas(graph) : null;
    });
    protected readonly selection = this.workspace.selection;
    protected readonly selectedState = computed(() =>
        this.selection()?.kind === 'node' ? this.workspace.graph()?.states.find(state => state.id === this.selection()?.id) : undefined,
    );
    protected readonly selectedEdge = computed(() =>
        this.selection()?.kind === 'connection' ? this.workspace.graph()?.transitions.find(edge => edge.id === this.selection()?.id) : undefined,
    );
    protected readonly issueByState = computed(() => new Map(this.workspace.issues().map(issue => [issue.target, issue.message])));
    protected readonly parameterKind = signal<AnimatorParameterSource['kind']>('boolean');
    private readonly reviewed = signal<{
        document: AnimatorDocument;
        source: string;
        clips: readonly ClipChoice[];
    } | null>(null);
    protected readonly reviewingClips = signal(false);
    protected readonly checkingClip = signal(false);
    protected readonly clipSourceReady = computed(() => this.editor.nativeAvailable && this.editor.snapshot()?.mode === 'edit');
    protected readonly reviewedClips = computed(() => {
        const reviewed = this.reviewed();
        const state = this.selectedState();
        return reviewed && state && reviewed.document === this.workspace.document() &&
            reviewed.source === this.clipSourceKey(state.clip) ? reviewed.clips : null;
    });
    protected readonly clipChoices = computed(() => {
        const choices = new Map<string, ClipChoice>();
        for (const choice of this.reviewedClips() ?? []) {
            choices.set(this.clipKey(choice.clip), choice);
        }
        const active = this.selectedState();
        const source = active ? this.clipSourceKey(active.clip) : null;
        for (const state of this.workspace.graph()?.states ?? []) {
            if (this.clipSourceKey(state.clip) !== source) continue;
            const key = this.clipKey(state.clip);
            if (!choices.has(key)) {
                const assetId = state.clip.kind === 'authored' ? state.clip.asset_id : null;
                const latest = this.reviewedClips()?.find(choice => choice.clip.kind === 'authored' && choice.clip.asset_id === assetId);
                choices.set(key, {label: assetId
                    ? latest ? `${latest.label} (previous revision)` : assetId
                    : state.clip.kind === 'imported' ? `Clip ${state.clip.clip_index + 1}` : 'Authored clip',
                    clip: state.clip});
            }
        }
        return [...choices.values()];
    });
    protected readonly clipOptions = computed(() => this.clipChoices()
        .map(choice => ({id: this.clipKey(choice.clip), label: choice.label})));
    protected readonly updatedClip = computed(() => {
        const clip = this.selectedState()?.clip;
        if (clip?.kind !== 'authored') return null;
        return this.reviewedClips()?.find(choice => choice.clip.kind === 'authored' &&
            choice.clip.asset_id === clip.asset_id && choice.clip.expected_sha256 !== clip.expected_sha256) ?? null;
    });

    protected addState(graph: AnimatorGraph, name: string): void {
        const id = this.newId('state');
        const clip = this.selectedState()?.clip ?? graph.states[0].clip;
        if (this.workspace.edit({kind: 'add_state', state: {id, name: name.trim() || 'New State', clip, looping: true}})) {
            this.workspace.select({kind: 'node', id});
            this.focusItem(id, 'state');
        }
    }

    protected updateState(state: AnimatorState, update: Partial<Pick<AnimatorState, 'name' | 'clip' | 'looping'>>): void {
        this.workspace.edit({kind: 'update_state', state: {...state, ...update}});
    }

    protected async chooseClip(state: AnimatorState, key: string): Promise<void> {
        const choice = this.clipChoices().find(choice => this.clipKey(choice.clip) === key);
        if (!choice || this.checkingClip() || key === this.clipKey(state.clip)) return;
        const actor = this.workspace.boundActor();
        if (choice.clip.kind !== 'authored' || !actor) {
            this.updateState(state, {clip: choice.clip});
            return;
        }
        const binding = actor.animator?.settings.binding;
        const snapshot = this.editor.snapshot();
        if (binding?.kind !== 'visual' || !snapshot) return;
        const generation = this.editor.workspaceGeneration();
        const current = () => !this.lifetime.destroyed && this.editor.workspaceGeneration() === generation &&
            this.editor.snapshot() === snapshot && this.workspace.boundActor() === actor && this.selectedState() === state;
        this.checkingClip.set(true);
        try {
            const clip = await this.editor.openAuthoredClip(choice.clip.asset_id, generation);
            if (!current()) return;
            if (clip.asset.asset_id !== choice.clip.asset_id || clip.asset.fingerprint !== choice.clip.expected_sha256) {
                throw new Error('This clip changed after review. Reload the available clips.');
            }
            const descendants = new Set(animatorDescendants(actor, snapshot.document).map(entity => entity.key));
            const bindings = new Map(binding.targets?.map(item => [animatorChannelKey(item.channel), item.entity_key]));
            const owner = clip.clip.owner;
            const missing = clip.clip.tracks.some(({target}) => {
                const direct = target.kind === 'scene' && owner.kind === 'scene' && owner.scene_id === snapshot.active_scene_id
                    ? target.entity_key : '';
                return !descendants.has(bindings.get(animatorChannelKey(target)) ?? direct);
            });
            if (missing) throw new Error('This clip has channels that do not resolve to visible children of the bound actor. Review the Actor bindings in the Inspector.');
            this.updateState(state, {clip: choice.clip});
        } catch (error) {
            if (current()) this.workspace.showError(error);
        } finally {
            if (!this.lifetime.destroyed) this.checkingClip.set(false);
        }
    }

    protected ensureClips(state: AnimatorState): void {
        if (!this.reviewedClips()) void this.reviewClips(state);
    }

    protected clipKey(clip: AnimatorClipRef): string {
        return clip.kind === 'imported' ? JSON.stringify([this.clipSourceKey(clip), clip.clip_index])
            : JSON.stringify([clip.kind, clip.asset_id, clip.expected_sha256]);
    }

    private clipSourceKey(clip: AnimatorClipRef): string {
        if (clip.kind === 'authored') return clip.kind;
        const source = clip.source;
        return JSON.stringify([clip.kind, source.asset_id, source.expected_sha256, source.scene_index,
            source.mesh_node, source.skin_index, source.character]);
    }

    protected async reviewClips(state: AnimatorState): Promise<void> {
        const snapshot = this.editor.snapshot();
        const document = this.workspace.document();
        if (!snapshot || !document || !this.clipSourceReady() || this.reviewingClips()) return;
        const generation = this.editor.workspaceGeneration();
        const current = () => !this.lifetime.destroyed && this.editor.workspaceGeneration() === generation &&
            this.workspace.document() === document;
        const source = this.clipSourceKey(state.clip);
        this.reviewingClips.set(true);
        this.reviewed.set(null);
        this.workspace.clearError();
        try {
            let clips: readonly ClipChoice[];
            if (state.clip.kind === 'imported') {
                const expected = state.clip.source;
                const review = await this.editor.inspectAnimation(expected.asset_id, generation, snapshot.revision);
                const revised = review.metadata.source;
                if (!canResolveAnimationSource(expected, revised)) throw new Error('The imported animation source changed. Review its binding before changing clips.');
                const sameRevision = sameAnimationRevision(expected, revised);
                const clipSlots = sameRevision ? review.metadata.clips : (expected.character?.clips ?? []).map((_, index) => {
                    const actual = resolveAnimationClip(expected, revised, index);
                    const metadata = review.metadata.clips.find(clip => clip.index === actual);
                    if (!metadata) throw new Error('A previously assigned clip is missing from the reviewed Character.');
                    return {...metadata, index};
                });
                clips = clipSlots.map(clip => ({
                    label: clip.name,
                    clip: {kind: 'imported', source: expected, clip_index: clip.index},
                }));
            } else {
                const entries = await this.editor.listAuthoredClips(generation);
                clips = entries.map(asset => ({
                    label: asset.path,
                    clip: {kind: 'authored', asset_id: asset.asset_id, expected_sha256: asset.fingerprint},
                }));
            }
            if (current()) this.reviewed.set({document, source, clips});
        } catch (error) {
            const state = this.selectedState();
            if (current() && state && this.clipSourceKey(state.clip) === source) this.workspace.showError(error);
        } finally {
            this.reviewingClips.set(false);
        }
    }

    protected connect(from: string, to: string, expectedRevision = this.workspace.revision(), focus = true): void {
        const id = this.newId('transition');
        if (this.workspace.edit({kind: 'connect_states', from, to, id, expectedRevision})) {
            this.workspace.select({kind: 'connection', id});
            if (focus) this.focusItem(id, 'transition');
        }
    }

    protected canvasEdit(edit: GraphCanvasEdit): void {
        if (edit.kind === 'connect') this.connect(edit.from.node, edit.to.node, edit.revision, false);
        else if (edit.kind === 'move_node') this.workspace.edit({kind: 'move_state', id: edit.id, position: edit.position});
        else if (edit.kind === 'remove_node') this.remove('state', edit.id, false);
        else this.remove('transition', edit.id, false);
    }

    protected remove(kind: 'state' | 'transition', id: string, focus = true): void {
        if (!this.workspace.edit({kind: kind === 'state' ? 'remove_state' : 'remove_transition', id})) return;
        if (focus) {
            const selected = this.selection();
            if (selected) this.focusItem(selected.id, selected.kind === 'node' ? 'state' : 'transition');
        }
    }

    protected updateEdge(edge: AnimatorTransition, update: Partial<Omit<AnimatorTransition, 'id'>>): void {
        this.workspace.edit({kind: 'update_transition', transition: {...edge, ...update}});
    }

    protected chooseCondition(graph: AnimatorGraph, edge: AnimatorTransition, id: string): void {
        const parameter = graph.parameters.find(parameter => parameter.id === id);
        let condition: AnimatorCondition = {kind: 'always'};
        if (parameter) condition = isTrigger(parameter) ? {kind: 'trigger', parameter: id} : {kind: 'bool', parameter: id, value: true};
        this.updateEdge(edge, {condition});
    }

    protected chooseParameterKind(kind: string): void {
        if (kind === 'boolean' || kind === 'grounded' || kind === 'moving' || kind === 'jumped' || kind === 'action_accepted') {
            this.parameterKind.set(kind);
        }
    }

    protected addParameter(name: string, sourceValue: string, initial: boolean): void {
        const kind = this.parameterKind();
        let source: AnimatorParameterSource;
        switch (kind) {
            case 'boolean':
                source = {kind, default: initial};
                break;
            case 'grounded':
            case 'jumped':
                source = {kind};
                break;
            case 'moving': {
                const minimum_mm_per_second = Number(sourceValue);
                if (!Number.isInteger(minimum_mm_per_second) || minimum_mm_per_second < 1 || minimum_mm_per_second > 10_000) {
                    this.workspace.showError('Enter a movement threshold from 1 to 10,000 mm/s.');
                    return;
                }
                source = {kind, minimum_mm_per_second};
                break;
            }
            case 'action_accepted':
                if (!validGameActionId(sourceValue)) {
                    this.workspace.showError('Enter the ID of an existing game action.');
                    return;
                }
                source = {kind, action: sourceValue};
                break;
        }
        this.workspace.edit({kind: 'add_parameter', parameter: {id: this.newId('parameter'), name: name.trim(), source}});
    }

    protected parameterSource(kind: string): string {
        switch (kind) {
            case 'boolean': return 'Boolean';
            case 'grounded': return 'Grounded';
            case 'moving': return 'Moving';
            case 'jumped': return 'Jumped';
            default: return 'Action Accepted';
        }
    }

    protected stateName(graph: AnimatorGraph, id: string): string {
        return graph.states.find(state => state.id === id)?.name ?? id;
    }

    protected shortcut(event: KeyboardEvent): void {
        switch (resolveEditorShortcut(event)) {
            case 'document.save':
                // Some graph properties publish on change when the field loses focus.
                if (event.target instanceof HTMLElement && event.target.matches('input,select,textarea')) {
                    event.target.blur();
                }
                void this.workspace.save();
                break;
            case 'document.undo':
                this.workspace.undo();
                break;
            case 'document.redo':
                this.workspace.redo();
                break;
            default:
                return;
        }
        event.preventDefault();
        event.stopPropagation();
    }

    private focusItem(id: string, kind: 'state' | 'transition'): void {
        afterNextRender(() => {
            const item = [...this.element.querySelectorAll<HTMLButtonElement>(`[data-${kind}-id]`)]
                .find(button => button.dataset[kind + 'Id'] === id);
            item?.focus();
        }, {injector: this.injector});
    }

    private newId(kind: 'state' | 'parameter' | 'transition'): string {
        return `${kind}_${globalThis.crypto.randomUUID().replaceAll('-', '').slice(0, 20)}`;
    }
}
