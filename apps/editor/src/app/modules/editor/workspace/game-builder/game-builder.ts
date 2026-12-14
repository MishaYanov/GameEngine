import {
    afterNextRender, Component, computed, effect, ElementRef, inject, Injector, input, linkedSignal,
    output, signal, untracked, viewChild,
} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EditorSnapshot} from '../../../../core/editor/editor.models';
import {BlueprintLibrary} from './blueprint-library';
import {DesignWorkspace} from './design/design-workspace';
import {
    type BuilderDraft, type BuilderTool, type CapturedObject, type Proposal, type Review, type Status,
    type Step, defaultDraft, labels, optionalTools, presets, recipe, steps,
} from './game-builder.models';
import {StepFields} from './step-fields';

type Page = 'Setup' | 'Blueprints' | 'Design';
interface Preview {
    request: {draft: BuilderDraft; proposal_id?: string};
    review: Review;
    scope: string;
}

@Component({
    selector: 'editor-game-builder',
    imports: [StepFields, BlueprintLibrary, DesignWorkspace],
    templateUrl: './game-builder.html',
    styleUrls: ['./builder-fields.scss', './game-builder.scss'],
})
export class GameBuilder {
    readonly active = input(false);
    readonly blocked = input(false);
    readonly canOpen = input<(tool: BuilderTool) => boolean>(() => true);
    readonly toolRequested = output<BuilderTool>();
    readonly worldRequested = output<{sketch?: BuilderDraft; proposal?: boolean}>();
    readonly worldSpawn = input<BuilderDraft['spawn'] | null>(null);
    readonly worldConfigured = output<void>();
    private readonly injector = inject(Injector);
    private readonly title = viewChild.required<ElementRef<HTMLElement>>('title');
    private readonly reviewTitle = viewChild<ElementRef<HTMLElement>>('reviewTitle');
    private readonly documents = viewChild(DesignWorkspace);
    protected readonly editor = inject(EditorService);
    protected readonly sceneName = computed(() => {
        const snapshot = this.editor.snapshot();
        const path = snapshot?.scenes?.find(scene => scene.id === snapshot.active_scene_id)?.asset_path;
        return path?.split('/').at(-1)?.replace(/\.json$/i, '') ?? 'Active scene';
    });
    protected readonly steps = steps;
    protected readonly allSteps: Step[] = [...steps, 'npc', 'objective'];
    protected readonly labels = labels;
    protected readonly presets = presets;
    protected readonly options = optionalTools;
    protected readonly pages: Page[] = ['Setup', 'Blueprints', 'Design'];
    protected readonly page = linkedSignal({source: this.editor.workspaceGeneration, computation: (): Page => 'Setup'});
    protected readonly showDocs = signal(false);
    private readonly context = computed(() => this.editor.workspaceGeneration() + ':' + this.editor.snapshot()?.active_scene_id);
    private readonly scope = computed(() => [this.context(), this.editor.snapshot()?.revision, this.editor.assetCatalogVersion()].join(':'));
    protected readonly unavailable = computed(() => this.blocked() || !this.active() || this.editor.playing()
        || this.editor.snapshot()?.transaction !== null || !this.editor.nativeAvailable);
    protected readonly busy = signal(false);
    protected readonly status = linkedSignal({source: this.context, computation: (): Status | null => null});
    protected readonly draft = linkedSignal({source: this.context, computation: defaultDraft});
    protected readonly expanded = linkedSignal({source: this.context, computation: (): Step | null => null});
    protected readonly notice = linkedSignal({source: this.context, computation: () => ''});
    protected readonly error = linkedSignal({source: this.context, computation: () => ''});
    protected readonly preview = linkedSignal({source: this.context, computation: (): Preview | null => null});
    protected readonly stale = computed(() => {
        const item = this.preview();
        return item?.scope !== this.scope() ||
            (!!item.request.proposal_id && item.request.proposal_id !== this.proposal()?.id);
    });
    protected readonly playerTarget = computed(() => {
        const key = this.preview()?.request.draft.player_key ?? this.preview()?.review.status.player_key;
        const entity = this.editor.document()?.entities.find(item => item.key === key);
        return entity ? entity.name + ' · ' + entity.key : 'New local player';
    });
    protected readonly missingInput = computed(() => {
        const id = this.draft().input_asset;
        return id && !this.editor.catalogueFiles().some(file => file.asset_id === id && file.kind === 'input_actions');
    });
    protected readonly missingObject = computed(() => {
        const key = this.draft().player_key;
        return key && !this.editor.document()?.entities.some(item => item.key === key);
    });
    protected readonly ready = computed(() => steps.filter(step => this.status()?.[step]).length);
    protected readonly proposal = computed(() => this.status()?.pending ?? null);
    protected readonly designProposal = computed(() => this.proposal()?.design ?? null);
    private serial = 0;
    private readonly refreshedScope = signal<string | null>(null);

    constructor() {
        effect(cleanup => {
            const scope = this.scope();
            if (this.unavailable()) {
                this.refreshedScope.set(null);
                return;
            }
            // Coalesce changes from interactive scene edits. Never query the collision world on every drag frame.
            const timer = setTimeout(() => {
                if (scope === this.scope() && scope !== this.refreshedScope()) void this.refresh(false);
            }, untracked(this.status) ? 160 : 0);
            cleanup(() => clearTimeout(timer));
        });
        // The drawer can be mounted before it becomes active. Consume this request only after
        // readiness has been checked against the applied terrain, never a previous scene.
        effect(() => {
            const spawn = this.worldSpawn();
            const status = this.status();
            if (!spawn || !status || this.unavailable() || this.refreshedScope() !== this.scope()) return;
            untracked(() => {
                this.page.set('Setup');
                this.change({spawn, steps: steps.filter(step => step !== 'map' && !status[step])});
                this.expanded.set('spawn');
                this.notice.set('Review the start position on the generated terrain. Select Review changes to keep the current map.');
                this.worldConfigured.emit();
            });
        });
    }

    focus(): void { this.title().nativeElement.focus(); }

    canLeaveProject(): boolean {
        if (this.documents()?.canLeaveProject() === false) {
            this.navigate('Design');
            return false;
        }
        return !this.busy();
    }

    protected navigate(page: Page): void {
        if (page === 'Design') this.showDocs.set(true);
        this.page.set(page);
        this.focus();
    }

    protected async refresh(explicit = true): Promise<void> {
        if (this.unavailable()) return;
        const scope = this.scope();
        const serial = ++this.serial;
        const current = () => serial === this.serial && scope === this.scope() && !this.unavailable();
        try {
            const status = await this.editor.gameBuilder<Status>('status', {});
            if (!current()) return;
            if (!this.status()) this.reset(status);
            this.status.set(status);
            this.refreshedScope.set(scope);
            if (explicit) {
                this.error.set('');
                this.notice.set(this.ready() + ' of ' + steps.length + ' steps ready. Review incomplete steps below.');
            }
            void this.editor.assets().catch(error => {
                if (current()) this.error.set(error instanceof Error ? error.message : String(error));
            });
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        }
    }

    protected reset(status: Status): void {
        const missing = steps.filter(key => !status[key]);
        this.draft.set({...defaultDraft(), ...status.current, steps: missing});
        this.preview.set(null);
        this.error.set('');
        this.notice.set('');
    }

    protected toggle(step: Step, include: boolean): void {
        const selected = new Set(this.draft().steps);
        if (include) selected.add(step);
        else selected.delete(step);
        this.change({steps: this.allSteps.filter(key => selected.has(key))});
    }

    protected configure(step: Step): void {
        if (!this.allSteps.includes(step)) return;
        this.expanded.set(step);
        this.change({steps: [step]});
        this.navigate('Setup');
    }

    protected change(patch: Partial<BuilderDraft>, step?: Step): void {
        const next = {...this.draft(), ...patch};
        if (step && !next.steps.includes(step)) next.steps = [...next.steps, step];
        this.draft.set(next);
        this.preview.set(null);
        this.notice.set('');
        this.error.set('');
    }

    protected capture(): void {
        void this.run(async current => {
            const objects = await this.editor.gameBuilder<CapturedObject[]>('capture', {});
            if (!current()) return;
            this.change({preset: 'selection', objects, steps: ['map'], replace_map: false});
            this.expanded.set('map');
            this.navigate('Setup');
            this.notice.set('Captured ' + objects.length + ' objects. Adjust placement or save a blueprint.');
        });
    }

    protected reviewProposal(proposal: Proposal): void {
        if (proposal.world) this.worldRequested.emit({proposal: true});
        else if (proposal.design) this.navigate('Design');
        else if (proposal.draft) this.review(proposal.draft, proposal.id);
    }

    protected stateLabel(step: Step, status: Status): string {
        if (step === 'player' && this.missingObject()) return 'Conflict';
        if (step === 'input' && this.missingInput()) return 'Missing asset';
        return status[step] ? 'Ready' : step === 'npc' || step === 'objective' ? 'Optional' : 'Incomplete';
    }

    protected configureProposals(allow: boolean): void {
        void this.run(async current => {
            const allowed = await this.editor.gameBuilder<boolean>('proposals', {allow});
            if (!current()) return;
            this.status.update(status => status && {...status, allow_proposals: allowed, pending: allowed ? status.pending : null});
            if (!allowed && this.preview()?.request.proposal_id) this.preview.set(null);
            await this.refresh(false);
        });
    }

    protected dismiss(): void {
        const id = this.proposal()?.id;
        if (!id) return;
        void this.run(async current => {
            await this.editor.gameBuilder<boolean>('dismiss', {id});
            if (!current()) return;
            if (this.preview()?.request.proposal_id === id) this.preview.set(null);
            await this.refresh(false);
        });
    }

    protected essentials(): void {
        const status = this.status();
        if (!status) return;
        const missing = steps.filter(key => !status[key]);
        this.review(recipe(this.draft(), missing));
    }

    protected single(step: Step): void { this.review(recipe(this.draft(), [step])); }

    protected review(draft = recipe(this.draft()), proposalId?: string): void {
        const request = proposalId ? {draft, proposal_id: proposalId} : {draft};
        this.preview.set(null);
        void this.run(async current => {
            const scope = this.scope();
            const review = await this.editor.gameBuilder<Review>('preview', request);
            if (!current()) return;
            this.preview.set({scope, request, review});
            this.page.set('Setup');
            afterNextRender(() => this.reviewTitle()?.nativeElement.focus(), {injector: this.injector});
        });
    }

    protected apply(): void {
        const item = this.preview();
        if (!item || this.stale()) return;
        void this.run(async current => {
            await this.editor.gameBuilder<EditorSnapshot>('apply', {...item.request, preview_hash: item.review.preview_hash});
            if (!current()) return;
            this.preview.set(null);
            this.notice.set('Applied to the scene. Use Undo to revert, or Save All to keep the changes.');
            await this.refresh(false);
        });
    }

    private async run(task: (current: () => boolean) => Promise<void>): Promise<void> {
        if (this.unavailable() || this.busy()) return;
        const context = this.context();
        const current = () => context === this.context();
        this.busy.set(true);
        this.error.set('');
        this.notice.set('');
        try {
            await task(current);
        } catch (error) {
            if (current()) {
                this.error.set(error instanceof Error ? error.message : String(error));
                this.focus();
            }
        } finally {
            this.busy.set(false);
        }
    }
}
