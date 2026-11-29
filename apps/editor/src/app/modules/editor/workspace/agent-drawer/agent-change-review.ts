import {Component, computed, DestroyRef, inject, input, output, signal, viewChild, type ElementRef} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import type {Vec3} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {sceneInspectorSubject} from '../inspector-panel/inspector-subject';
import {AgentAnswerActions} from './agent-answer-actions';
import type {AgentSelectionContext} from './agent-selection-context';
import {
    interpretSceneEdit, parsePosition, type AgentOperation, type AgentProposal, type AgentTarget,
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
    protected readonly operation = computed<AgentOperation | null>(() => {
        const kind = this.operationKind(), value = this.value().trim();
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
    protected readonly canPreview = computed(() => {
        const operation = this.operation();
        return !!this.scope() && !this.pending() && !!operation && (operation.kind === 'create_point_light' ||
            this.selection().some(key => this.matches().some(target => target.key === key && target.editable)));
    });

    constructor() {
        this.destroy.onDestroy(() => this.discard(this.proposal()));
    }

    async prepareRequest(prompt: string, context = this.availableTarget()): Promise<void> {
        if (!this.scope() || this.pending()) return;
        const panel = this.drawer()?.nativeElement;
        if (panel) panel.open = true;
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

    protected setKind(value: string): void {
        if (value === 'rename' || value === 'move_by' || value === 'move_to' || value === 'create_point_light') {
            this.operationKind.set(value);
            this.resetReview();
        }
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

    protected async preview(): Promise<void> {
        const scope = this.scope(), operation = this.operation();
        if (!scope || !operation || !this.canPreview()) return;
        this.resetReview();
        const request_id = crypto.randomUUID();
        const targets = operation.kind === 'create_point_light' ? [] : this.selection();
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
