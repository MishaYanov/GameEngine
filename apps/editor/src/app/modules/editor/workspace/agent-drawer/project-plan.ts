import {Component, computed, DestroyRef, inject, linkedSignal, output, Service, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {type BuilderDraft, labels, type Step} from '../game-builder/game-builder.models';
import {profiles} from '../game-builder/project-start';
import {GameplayChecks} from '../playtest/gameplay-checks';

export interface PlanRequest {setup: BuilderDraft | null; world: 'forest' | 'village' | null; manual?: 'animation'}
interface DesignSource {id: string; title: string; hash: string; shared: boolean}
interface Plan extends PlanRequest {
    steps: {id: Step; complete: boolean}[];
    source: {hash: string; tasks: {id: string; line: number; title: string; status: string}[]} | null;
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
    protected readonly error = linkedSignal({source: this.context, computation: () => ''});
    protected readonly assets = computed(() => Object.entries(this.plan()?.assets ?? {}).map(([kind,n]) => n + ' ' + kind.toLowerCase()).join(' · '));
    private ticket = 0;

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
        if (current.next === 'inspector' && !current.world && !current.setup) {
            this.requested.emit({world: null, setup: null, manual: 'animation'});
        } else {
            this.requested.emit({world: current.world, setup: current.setup});
        }
    }
}
