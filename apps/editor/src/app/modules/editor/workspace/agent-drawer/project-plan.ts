import {Component, computed, DestroyRef, effect, inject, linkedSignal, output, Service, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {type BuilderDraft, labels, type Step} from '../game-builder/game-builder.models';
import {profiles} from '../game-builder/project-start';
import {type DesignDocument, type DesignTask} from '../game-builder/design/design-markdown';
import {DesignDraft} from '../game-builder/design/design-workspace';
import {type CheckReport, GameplayChecks, GameplayRunner} from '../playtest/gameplay-checks';

export interface PlanRequest {setup: BuilderDraft | null; world: 'forest' | 'village' | null; manual?: 'animation'}
interface DesignSource {id: string; title: string; hash: string; shared: boolean}
interface PlanTask extends DesignTask {
    missing: string[];
    waiting_for: string[];
    action: 'done' | 'accept' | 'blocked' | 'checks' | 'setup' | 'suggestion';
}
interface TaskPlan {
    id: string;
    hash: string;
    tasks: PlanTask[];
    issues: {line: number; message: string}[];
    progress: {done: number; total: number; ready: number; blocked: number; checks: number; setup: number; suggested: number};
}
interface Plan extends PlanRequest {
    steps: {id: Step; complete: boolean}[];
    source: TaskPlan | null;
    checks: CheckReport;
    objects: number;
    assets: Record<string, number>;
    revision: number;
    next: string;
}

@Service()
class PlanPreferences {
    private readonly editor = inject(EditorService);
    private readonly context = computed(() => this.editor.workspaceGeneration() + '/' + this.editor.snapshot()?.active_scene_id);
    readonly profile = linkedSignal({source: this.context, computation: () => ''});
    readonly starter = linkedSignal({source: this.context, computation: () => 'map'});
    readonly document = linkedSignal({source: this.context, computation: () => ''});
}

@Component({
    selector: 'editor-project-plan',
    imports: [GameplayChecks],
    templateUrl: './project-plan.html',
    styleUrl: './project-plan.scss',
})
export class ProjectPlan {
    readonly requested = output<PlanRequest>();
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    private readonly draft = inject(DesignDraft);
    protected readonly runner = inject(GameplayRunner);
    protected readonly options = inject(PlanPreferences);
    private readonly context = computed(() => [this.editor.workspaceGeneration(), this.editor.snapshot()?.active_scene_id,
        this.editor.snapshot()?.revision, this.editor.snapshot()?.mode, this.editor.assetCatalogVersion?.()].join('/'));
    protected readonly editing = computed(() => this.editor.snapshot()?.mode === 'edit');
    protected readonly expanded = linkedSignal({source: this.editor.workspaceGeneration, computation: () => false});
    protected readonly pending = signal(false);
    protected readonly profiles = profiles;
    protected readonly labels = labels;
    protected readonly documents = linkedSignal({source: this.context, computation: (): DesignSource[] => []});
    protected readonly plan = linkedSignal({source: this.context, computation: (): Plan | null => null});
    protected readonly dirty = computed(() => this.draft.dirty() && this.draft.document()?.id === this.options.document());
    protected readonly shared = computed(() => this.documents().find(d => d.id === this.options.document())?.shared);
    protected readonly taskStates = {done: 'Done', accept: 'Ready', blocked: 'Blocked', checks: 'Check', setup: 'Setup', suggestion: 'Suggestion'};
    protected readonly byId = computed(() => new Map(this.plan()?.source?.tasks.map(t => [t.id, t])));
    protected readonly tasks = computed(() => {
        const order = (task: PlanTask) => {
            if (task.action === 'done') return 5;
            if (task.action === 'suggestion') return 4;
            if (task.action === 'blocked') return 3;
            return task.priority === 'high' ? 0 : task.priority === 'low' ? 2 : 1;
        };
        return [...(this.plan()?.source?.tasks ?? [])].sort((a, b) => order(a) - order(b));
    });
    protected readonly error = linkedSignal({source: this.context, computation: () => ''});
    protected readonly assets = computed(() => Object.entries(this.plan()?.assets ?? {}).map(([kind,n]) => n + ' ' + kind.toLowerCase()).join(' · '));
    private ticket = 0;

    constructor() {
        // Gameplay runs only on explicit user request or opt-in. Recompute task
        // evidence on both start and finish so an old pass never survives a rerun.
        let last = this.runner.result()?.state;
        let scope = this.context();
        effect(() => {
            const state = this.runner.result()?.state;
            const current = this.context();
            if (last === state && scope === current) return;
            last = state;
            scope = current;
            untracked(() => void this.refresh());
        });
    }

    open(): void {
        this.expanded.set(true);
        void this.refresh();
    }
    protected toggle(): void {
        if (!this.expanded()) this.open();
        else {
            ++this.ticket;
            this.expanded.set(false);
            this.pending.set(false);
        }
    }
    protected async refresh(): Promise<Plan | undefined> {
        if (!this.editing() || !this.expanded()) return;
        const id = ++this.ticket;
        const scope = this.context();
        const valid = () => !this.destroy.destroyed && id === this.ticket && scope === this.context();
        this.pending.set(true);
        this.error.set('');
        this.plan.set(null);
        try {
            const {documents} = await this.editor.gameBuilder<{documents: DesignSource[]}>('design', {action:'list'});
            if (!valid()) return;
            this.documents.set(documents);
            const doc = documents.find(item => item.id === this.options.document());
            if (!doc && this.options.document()) {
                this.options.document.set('');
                throw new Error('The selected document is unavailable. Choose a new source.');
            }
            const plan = await this.editor.gameBuilder<Plan>('project_plan', {
                ...(this.options.profile() ? {profile:this.options.profile()} : {}),
                starter:this.options.starter(),
                ...(doc ? {id:doc.id,expected_hash:doc.hash} : {}),
            });
            if (!valid()) return;
            this.plan.set(plan);
            return plan;
        } catch (e) {
            if (valid()) this.error.set(String(e));
            return;
        } finally {
            if (id === this.ticket) this.pending.set(false);
        }
    }

    protected async complete(task: PlanTask): Promise<void> {
        const source = this.plan()?.source;
        if (!source || task.action !== 'accept' || this.pending() || this.dirty() || this.runner.busy()) return;
        const context = this.context();
        const ticket = ++this.ticket;
        const valid = () => ticket === this.ticket && !this.destroy.destroyed && context === this.context();
        const generation = this.editor.workspaceGeneration();
        this.pending.set(true);
        this.error.set('');
        try {
            const updated = await this.editor.gameBuilder<DesignDocument>('design', {
                action: 'complete_task', id: source.id, expected_hash: source.hash, task_id: task.id,
            });
            if (generation === this.editor.workspaceGeneration() && this.draft.saved()?.id === source.id
                && this.draft.saved()?.hash === source.hash && !this.draft.dirty()) {
                this.draft.saved.set(updated);
                this.draft.document.set(updated);
            }
            if (valid()) await this.refresh();
        } catch (error) {
            if (valid()) this.error.set(String(error));
        } finally {
            if (ticket === this.ticket) this.pending.set(false);
        }
    }

    protected async reviewTask(task: PlanTask): Promise<void> {
        const source = this.plan()?.source;
        if (!source || task.action !== 'setup' || this.pending()) return;
        const context = this.context();
        const ticket = ++this.ticket;
        const valid = () => ticket === this.ticket && !this.destroy.destroyed && context === this.context();
        this.pending.set(true);
        this.error.set('');
        try {
            const focused = await this.editor.gameBuilder<Plan>('project_plan', {
                ...(this.options.profile() ? {profile: this.options.profile()} : {}),
                starter: this.options.starter(),
                id: source.id, expected_hash: source.hash, task_id: task.id,
            });
            if (valid()) this.transfer(focused);
        } catch (error) {
            if (valid()) this.error.set(String(error));
        } finally {
            if (ticket === this.ticket) this.pending.set(false);
        }
    }

    protected async proceed(): Promise<void> {
        const reviewed = this.plan();
        if (!reviewed) return;
        // Re-read document revisions and scene state before transferring a suggestion.
        const current = await this.refresh();
        if (!current || this.destroy.destroyed || !this.expanded() || current !== this.plan()) return;
        if (JSON.stringify(reviewed) !== JSON.stringify(current)) {
            this.error.set('The plan changed. Review the updated steps.');
            return;
        }
        this.transfer(current);
    }

    private transfer(current: Plan): void {
        if (current.next === 'inspector' && !current.world && !current.setup) {
            this.requested.emit({world: null, setup: null, manual: 'animation'});
        } else if (current.world || current.setup) {
            this.requested.emit({world: current.world, setup: current.setup});
        }
    }
}
