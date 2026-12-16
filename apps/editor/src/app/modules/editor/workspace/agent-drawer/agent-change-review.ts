import {DecimalInput} from '../../../../shared/decimal-input';
import {
    Component,
    computed,
    DestroyRef,
    type ElementRef,
    inject,
    input,
    output,
    signal,
    viewChild
} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import type {Vec3} from '../../../../core/editor/editor.models';
import type {FoliageReview, WorldTrail} from '../../../../core/editor/world-authoring.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {sceneInspectorSubject} from '../inspector-panel/inspector-subject';
import {AgentAnswerActions} from './agent-answer-actions';
import type {AgentSelectionContext} from './agent-selection-context';
import {
    type AgentOperation,
    type AgentProposal,
    type AgentTarget,
    interpretFoliageClearance,
    interpretSceneEdit,
    parsePosition,
} from './agent-task.models';

interface Scope {
    readonly local: number;
    readonly workspace_generation: number;
    readonly revision: number;
    readonly scene_id: string;
}

interface SearchResult {
    readonly targets: readonly AgentTarget[];
    readonly scene_id: string;
    readonly truncated: boolean;
}

interface ApplyReceipt {
    readonly request_id: string;
    readonly revision: number;
    readonly changed: number;
}

@Component({
    selector: 'editor-agent-change-review',
    imports: [DecimalInput],
    templateUrl: './agent-change-review.html',
    styleUrl: './agent-change-review.scss',
})
export class AgentChangeReview {
    readonly availableTarget = input<AgentSelectionContext | null>(null);
    readonly constraint = input('');
    readonly markedPoints = input<readonly Vec3[]>([]);
    readonly applied = output<ApplyReceipt>();
    private readonly drawer = viewChild<ElementRef<HTMLDetailsElement>>('review');
    private readonly queryInput = viewChild<ElementRef<HTMLInputElement>>('queryInput');
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly navigation = inject(AgentAnswerActions);
    private readonly destroy = inject(DestroyRef);

    protected readonly query = signal('');
    protected readonly operationKind = signal<AgentOperation['kind']>('move_by');
    protected readonly value = signal('');
    protected readonly lightName = signal('Point Light');
    protected readonly world = signal('');
    protected readonly trail = signal('');
    protected readonly trailDistance = signal('10');
    protected readonly selectedCells = signal<readonly string[]>([]);
    protected readonly keepAssets = signal<readonly string[]>([]);
    protected readonly keepSearch = signal('');
    protected readonly requestedKeep = signal('');
    protected readonly matchingAssets = computed(() => {
        const query = this.keepSearch().trim().toLocaleLowerCase();
        const nameQuery = query.length > 3 && query.endsWith('s') ? query.slice(0, -1) : query;
        const selected = new Set(this.keepAssets());
        if (!query && !selected.size) return [];
        const models = (this.editor.modelAssets() ?? []).flatMap(model => model.asset_id && (!model.kind || model.kind === 'model')
            ? [{...model, asset_id: model.asset_id}] : []);
        return [
            ...models.filter(model => selected.has(model.asset_id)),
            ...models.filter(model => query && !selected.has(model.asset_id) &&
                (model.name.toLocaleLowerCase().includes(nameQuery) || model.path.toLocaleLowerCase().includes(nameQuery) ||
                    model.asset_id.toLocaleLowerCase() === query)).slice(0, 12),
        ];
    });
    protected readonly canPreview = computed(() => {
        const operation = this.operation();
        return !!this.scope() && !this.pending() && !!operation && (operation.kind === 'create_point_light' || operation.kind === 'thin_foliage' ||
            this.selection().some(key => this.matches().some(target => target.key === key && target.editable)));
    });
    private readonly trailsLoad = signal<{ scope: Scope; world: string; items: readonly WorldTrail[] } | null>(null);
    protected readonly trails = computed(() => {
        const load = this.trailsLoad();
        return load && load.world === this.world() && this.inWorkspace(load.scope) ? load.items : [];
    });
    private readonly regions = computed(() => this.editor.snapshot()?.project?.world_regions ?? []);
    protected readonly worlds = computed(() => [...new Set(this.regions().map(region => region.world))]);
    protected readonly pending = signal(false);
    protected readonly notice = signal<string | null>(null);
    protected readonly error = signal<string | null>(null);
    protected readonly proposal = signal<AgentProposal | null>(null);
    private readonly proposalScope = signal<Scope | null>(null);
    protected readonly selection = signal<readonly string[]>([]);
    private readonly searchResult = signal<{scope: Scope; result: SearchResult} | null>(null);

    protected readonly scope = computed<Scope | null>(() => {
        const snapshot = this.editor.snapshot();
        const native = this.viewport.state()?.workspace_generation;
        return snapshot?.mode === 'edit' && snapshot.transaction === null && typeof native === 'number' && Number.isSafeInteger(native)
            ? {local: this.editor.workspaceGeneration(), workspace_generation: native, revision: snapshot.revision, scene_id: snapshot.active_scene_id}
            : null;
    });
    private readonly currentResult = computed(() => {
        const result = this.searchResult();
        return result && this.current(result.scope) ? result.result : null;
    });
    protected readonly matches = computed(() => this.currentResult()?.targets ?? []);
    protected readonly hasSearch = computed(() => !!this.currentResult());
    protected readonly truncated = computed(() => this.currentResult()?.truncated ?? false);
    protected readonly proposalCurrent = computed(() => {
        const proposal = this.proposal(), scope = this.scope();
        const captured = this.proposalScope();
        return !!proposal && !!scope && !!captured && this.current(captured) &&
            proposal.workspace_generation === scope.workspace_generation && proposal.revision === scope.revision &&
            proposal.scene_id === scope.scene_id;
    });
    protected readonly cells = computed(() => this.regions().filter(region => region.world === this.world()));
    protected readonly operation = computed<AgentOperation | null>(() => {
        const kind = this.operationKind(), value = this.value().trim();
        if (kind === 'place_foliage') return null;
        if (kind === 'thin_foliage') {
            const distance = Number(this.trailDistance());
            const cellIds = this.selectedCells().filter(id => this.cells().some(cell => cell.scene === id));
            const trail = this.trail();
            return this.world() && cellIds.length && this.trails().some(item => item.object_key === trail)
            && Number.isFinite(distance) && distance >= 0.05 && distance <= 64
            && (!this.requestedKeep() || this.keepAssets().length)
                ? {
                    kind, world: this.world(), cell_ids: cellIds, trail_key: trail,
                    within_metres: distance, keep_asset_ids: this.keepAssets()
                } : null;
        }
        if (kind === 'rename') {
            return value && [...value].length <= 128 && !/\p{Cc}/u.test(value)
                ? {kind, name: value} : null;
        }
        const vector = parsePosition(value);
        if (!vector) return null;
        if (kind === 'move_by') return {kind, delta: vector};
        if (kind === 'move_to') return {kind, position: vector};
        const name = this.lightName().trim();
        return name && [...name].length <= 128 && !/\p{Cc}/u.test(name) ? {kind, name, position: vector} : null;
    });

    constructor() {
        this.destroy.onDestroy(() => this.discard(this.proposal()));
    }

    async prepareRequest(prompt: string, context = this.availableTarget()): Promise<void> {
        if (!this.scope() || this.pending()) return;
        const panel = this.drawer()?.nativeElement;
        if (panel) panel.open = true;
        const clearance = interpretFoliageClearance(prompt);
        if (clearance) {
            this.operationKind.set('thin_foliage');
            this.resetReview();
            this.trailDistance.set(String(clearance.distance));
            this.requestedKeep.set(clearance.keep);
            this.keepSearch.set(clearance.keep);
            this.keepAssets.set([]);
            await this.openFoliageScope();
            this.notice.set('Choose the exact trail and affected cells before previewing.');
            return;
        }
        const draft = interpretSceneEdit(prompt, this.markedPoints());
        if (!draft) {
            this.notice.set('Choose an edit below or say “move this by 1, 0, 0” or “place a point light here”.');
            this.queryInput()?.nativeElement.focus();
            return;
        }
        this.setKind(draft.operation.kind);
        this.setValue(draft.operation.kind === 'rename' ? draft.operation.name
            : (draft.operation.kind === 'move_by' ? draft.operation.delta : draft.operation.position).join(', '));
        if (draft.operation.kind === 'create_point_light') {
            this.setLightName(draft.operation.name);
            await this.preview();
            return;
        }
        const address = context?.subject.address;
        const key = address?.kind === 'scene' ? address.object : '';
        this.setQuery(draft.target || key);
        await this.find(!draft.target ? key : '', !!draft.target);
        if (this.selection().length === 1) await this.preview();
        else this.queryInput()?.nativeElement.focus();
    }

    protected setQuery(value: string): void {
        this.query.set(value.slice(0, 120));
        this.searchResult.set(null);
        this.selection.set([]);
        this.resetReview();
    }

    async prepareFoliageReview(review: FoliageReview): Promise<void> {
        const panel = this.drawer()?.nativeElement;
        if (panel) panel.open = true;
        const scope = this.scope();
        const {expected_generation, expected_revision, ...draft} = review.request;
        if (this.pending()) return;
        if (!scope || scope.local !== review.workspaceGeneration || expected_revision !== scope.revision ||
            expected_generation !== scope.workspace_generation || draft.scene_id !== scope.scene_id ||
            draft.operation.kind !== 'paint' || !review.preview.placements.length) {
            this.error.set('The brush preview is out of date. Preview the stroke again in World Map.');
            return;
        }
        this.operationKind.set('place_foliage');
        await this.previewOperation(scope, {
            kind: 'place_foliage',
            draft,
            preview_hash: review.preview.preview_hash
        }, []);
        if (!this.destroy.destroyed && panel?.open) panel.querySelector('summary')?.focus();
    }

    protected setKind(value: string): void {
        if (value === 'thin_foliage') {
            this.operationKind.set(value);
            this.resetReview();
            this.requestedKeep.set('');
            void this.openFoliageScope();
        } else if (value === 'rename' || value === 'move_by' || value === 'move_to' || value === 'create_point_light') {
            this.operationKind.set(value);
            this.resetReview();
        }
    }

    protected async chooseWorld(world: string): Promise<void> {
        const scope = this.scope();
        if (!scope || this.pending()) return;
        this.resetReview();
        this.world.set(world);
        this.trail.set('');
        this.selectedCells.set([]);
        this.keepAssets.set([]);
        this.trailsLoad.set(null);
        if (!world) return;
        await this.perform(async () => {
            const [trails, assets] = await Promise.allSettled([
                this.editor.listWorldTrails(world),
                this.editor.assets(),
            ]);
            if (!this.current(scope) || this.world() !== world) return;
            if (trails.status === 'rejected') throw trails.reason;
            this.trailsLoad.set({scope, world, items: trails.value});
            if (assets.status === 'rejected') throw assets.reason;
        });
    }

    protected chooseTrail(key: string): void {
        this.trail.set(key);
        this.resetReview();
    }

    protected setTrailDistance(value: string): void {
        this.trailDistance.set(value);
        this.resetReview();
    }

    protected pickCell(id: string, checked: boolean): void {
        this.selectedCells.update(ids => checked ? [...new Set([...ids, id])] : ids.filter(value => value !== id));
        this.resetReview();
    }

    protected pickKeepAsset(id: string, checked: boolean): void {
        if (checked && this.keepAssets().length === 32) return;
        this.keepAssets.update(ids => checked ? [...new Set([...ids, id])] : ids.filter(value => value !== id));
        this.resetReview();
    }

    protected setValue(value: string): void {
        this.value.set(value.slice(0, 128));
        this.resetReview();
    }

    protected setLightName(value: string): void {
        this.lightName.set(value.slice(0, 128));
        this.resetReview();
    }

    protected useMark(): void {
        const point = this.markedPoints().at(-1);
        if (point) this.setValue(point.join(', '));
    }

    protected async find(exactKey = '', useUniqueExactMatch = false): Promise<void> {
        const scope = this.scope();
        if (!scope || this.pending()) return;
        this.resetReview();
        this.searchResult.set(null);
        this.selection.set([]);
        const query = this.query();
        await this.perform(async () => {
            const result = await invoke<SearchResult>('editor_agent_find_targets', {request: {
                workspace_generation: scope.workspace_generation, revision: scope.revision, query,
            }});
            if (!this.current(scope) || query !== this.query() || scope.scene_id !== result.scene_id) return;
            this.searchResult.set({scope, result});
            if (exactKey && result.targets.some(row => row.key === exactKey && row.editable)) {
                this.selection.set([exactKey]);
            }
            if (useUniqueExactMatch && !result.truncated && result.targets.length === 1) {
                const [target] = result.targets;
                const folded = query.trim().toLowerCase();
                if (target.editable && [target.key, target.name, target.path].some(value => value.toLowerCase() === folded)) {
                    this.selection.set([target.key]);
                }
            }
            if (result.targets.length > 1 && !exactKey) this.notice.set('Choose the exact objects to change.');
        });
    }

    protected pick(key: string, checked: boolean): void {
        if (this.pending() || !this.matches().some(target => target.key === key && target.editable)) return;
        this.selection.update(keys => {
            if (!checked) return keys.filter(value => value !== key);
            return keys.includes(key) || keys.length >= 16 ? keys : [...keys, key];
        });
        this.resetReview();
    }

    protected async showTarget(target: AgentTarget): Promise<void> {
        const scope = this.scope(), snapshot = this.editor.snapshot();
        if (!scope || !snapshot || this.pending()) return;
        const subject = sceneInspectorSubject(snapshot, target.key, {
            workspaceGeneration: scope.local, nativeGeneration: scope.workspace_generation, revision: scope.revision,
        }, target.editable);
        const opened = await this.navigation.run({kind: 'show-object', target: {subject, label: target.name}});
        if (!opened && this.navigation.notice()) this.error.set(this.navigation.notice());
        if (opened) await this.find(target.key);
    }

    protected foliageAssetName(id: string): string {
        return this.editor.modelAssets()?.find(asset => asset.asset_id === id)?.name ?? id;
    }

    protected async preview(): Promise<void> {
        const scope = this.scope(), operation = this.operation();
        if (!scope || !operation || !this.canPreview()) return;
        const targets = operation.kind === 'create_point_light' || operation.kind === 'thin_foliage' ? [] : this.selection();
        await this.previewOperation(scope, operation, targets);
    }

    private async openFoliageScope(): Promise<void> {
        const active = this.scope()?.scene_id;
        const currentWorld = this.regions().find(region => region.scene === active || region.world === active)?.world;
        await this.chooseWorld(currentWorld ?? (this.worlds().length === 1 ? this.worlds()[0] : ''));
    }

    private async previewOperation(scope: Scope, operation: AgentOperation, targets: readonly string[]): Promise<void> {
        this.resetReview();
        const request_id = crypto.randomUUID();
        await this.perform(async () => {
            const proposal = await invoke<AgentProposal>('editor_agent_preview_proposal', {request: {
                workspace_generation: scope.workspace_generation, revision: scope.revision, request_id, targets, operation,
            }});
            if (this.drawer()?.nativeElement.open && this.current(scope) && proposal.request_id === request_id && proposal.scene_id === scope.scene_id &&
                proposal.workspace_generation === scope.workspace_generation && proposal.revision === scope.revision) {
                this.proposalScope.set(scope);
                this.proposal.set(proposal);
            } else {
                this.discard(proposal);
            }
        });
    }

    protected async apply(): Promise<void> {
        const proposal = this.proposal(), scope = this.scope();
        if (!proposal || !scope || this.pending() || !this.proposalCurrent()) return;
        await this.perform(async () => {
            const receipt = await invoke<ApplyReceipt>('editor_agent_apply_proposal', {request: {
                workspace_generation: scope.workspace_generation, request_id: proposal.request_id,
            }});
            if (!this.inWorkspace(scope) || receipt.request_id !== proposal.request_id) return;
            this.proposal.set(null);
            this.proposalScope.set(null);
            this.applied.emit(receipt);
            this.notice.set('Applied to ' + receipt.changed + (receipt.changed === 1 ? ' object. ' : ' objects. ') + 'Use Undo to restore it.');
            await this.editor.refresh();
        });
    }

    protected closePreview(open: boolean): void {
        if (!open) this.resetReview();
    }

    protected resetReview(): void {
        this.discard(this.proposal());
        this.proposal.set(null);
        this.proposalScope.set(null);
        this.notice.set(null);
        this.error.set(null);
    }

    protected position(values: readonly number[]): string {
        return values.map(value => value.toLocaleString(undefined, {maximumFractionDigits: 3, useGrouping: false})).join(', ');
    }

    private discard(proposal: AgentProposal | null): void {
        if (!proposal) return;
        void invoke('editor_agent_discard_proposal', {request: {
            workspace_generation: proposal.workspace_generation, request_id: proposal.request_id,
        }}).catch(() => undefined);
    }

    private inWorkspace(scope: Scope): boolean {
        return !this.destroy.destroyed && this.editor.workspaceGeneration() === scope.local &&
            this.viewport.state()?.workspace_generation === scope.workspace_generation;
    }

    private current(scope: Scope): boolean {
        const current = this.scope();
        return this.inWorkspace(scope) && current?.scene_id === scope.scene_id && current.revision === scope.revision;
    }

    private async perform(action: () => Promise<void>): Promise<void> {
        const generation = this.editor.workspaceGeneration();
        this.pending.set(true);
        this.error.set(null);
        try {
            await action();
        } catch (error) {
            if (!this.destroy.destroyed && this.editor.workspaceGeneration() === generation) {
                this.error.set(error instanceof Error ? error.message
                    : typeof error === 'string' ? error : 'The Editor could not prepare this change.');
            }
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }
}
