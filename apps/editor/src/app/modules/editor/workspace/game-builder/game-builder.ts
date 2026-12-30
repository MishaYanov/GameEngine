import {ActionError} from '../../components/action-error/action-error';
import {
    afterNextRender, Component, computed, DestroyRef, effect, ElementRef, inject, Injector, input, linkedSignal,
    output, signal, untracked, viewChild,
} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {InputMapRequest} from '../game-input/game-input-manager';
import type {WorldStarter} from '../world-builder/world-builder.models';
import type {EditorSnapshot} from '../../../../core/editor/editor.models';
import {BlueprintLibrary} from './blueprint-library';
import {DesignWorkspace} from './design/design-workspace';
import {ExpeditionSettings} from './expedition-settings';
import {ProjectGameplaySettings} from './project-gameplay-settings';
import {
    type BuilderDraft, type BuilderTool, type CapturedObject, type Proposal, type Review, type Status,
    type Step, defaultDraft, labels, optionalTools, placeOnWorld, presets, recipe, steps,
} from './game-builder.models';
import {StepFields} from './step-fields';
import {profiles, type GameProfile} from './project-start';

type Page = 'Setup' | 'Modules' | 'Blueprints' | 'Design' | 'Expedition' | 'Gameplay';
interface Preview {
    request: {draft: BuilderDraft; proposal_id?: string};
    review: Review;
    scope: string;
}

@Component({
    selector: 'editor-game-builder',
    imports: [ActionError, StepFields, BlueprintLibrary, DesignWorkspace, ExpeditionSettings, ProjectGameplaySettings],
    templateUrl: './game-builder.html',
    styleUrls: ['./builder-fields.scss', './game-builder.scss'],
})
export class GameBuilder {
    readonly active = input(false);
    readonly blocked = input(false);
    readonly canOpen = input<(tool: BuilderTool) => boolean>(() => true);
    readonly toolRequested = output<BuilderTool>();
    readonly inputActionsAvailable = input(false);
    readonly inputActionsRequested = output<InputMapRequest>();
    readonly worldRequested = output<{sketch?: BuilderDraft; proposal?: boolean; starter?: WorldStarter}>();
    readonly plannedDraft = input<BuilderDraft | 'animation' | null>(null);
    readonly planConsumed = output<void>();
    readonly initialProfile = input<GameProfile | null>(null);
    readonly profileConsumed = output<void>();
    private readonly pendingProfile = linkedSignal(() => this.initialProfile());
    private readonly pendingPlan = linkedSignal(() => this.plannedDraft());
    readonly worldSpawn = input<BuilderDraft['spawn'] | null>(null);
    readonly worldConfigured = output<void>();
    private readonly injector = inject(Injector);
    private readonly destroy = inject(DestroyRef);
    private readonly title = viewChild.required<ElementRef<HTMLElement>>('title');
    private readonly reviewTitle = viewChild<ElementRef<HTMLElement>>('reviewTitle');
    private readonly stepFields = viewChild<StepFields, ElementRef<HTMLElement>>(StepFields, {read: ElementRef});
    private readonly documents = viewChild(DesignWorkspace);
    private readonly expeditionSettings = viewChild(ExpeditionSettings);
    private readonly gameplaySettings = viewChild(ProjectGameplaySettings);
    protected readonly editor = inject(EditorService);
    protected readonly sceneName = computed(() => {
        const snapshot = this.editor.snapshot();
        const path = snapshot?.scenes?.find(scene => scene.id === snapshot.active_scene_id)?.asset_path;
        return path?.split('/').at(-1)?.replace(/\.json$/i, '') ?? 'Active scene';
    });
    protected readonly steps = steps;
    protected readonly standardSteps: Step[] = [...steps, 'npc', 'objective'];
    protected readonly allSteps: Step[] = [...this.standardSteps, 'supplies','animation'];
    protected readonly profiles = profiles;
    protected readonly profile = computed(() => profiles.find(item => item.id === this.draft().profile));
    protected readonly labels = labels;
    protected readonly presets = presets;
    protected readonly options = optionalTools;
    protected readonly expedition = computed(() => this.editor.capabilities()?.gameplay_modules?.find(item => item.id === 'expedition'));
    protected readonly showGameplay = linkedSignal({source: this.editor.workspaceGeneration, computation: () => false});
    protected readonly pages = computed<Page[]>(() => {
        const pages: Page[] = ['Setup', 'Modules'];
        if (this.editor.snapshot()?.project?.gameplay_module === 'project' || this.showGameplay()) pages.push('Gameplay');
        if (this.expedition()) pages.push('Expedition');
        return [...pages, 'Blueprints', 'Design'];
    });
    protected readonly showExpedition = signal(false);
    protected readonly moduleFilter = signal('');
    protected readonly matchingSteps = computed(() => {
        const query = this.moduleFilter().trim().toLowerCase();
        return this.allSteps.filter(step => (step + ' ' + labels[step]).toLowerCase().includes(query));
    });
    protected readonly matchingTools = computed(() => {
        const query = this.moduleFilter().trim().toLowerCase();
        return this.options.filter(group => [group.label, group.hint, ...group.actions.map(action => action[1])]
            .some(text => text.toLowerCase().includes(query)));
    });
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
        effect(() => {
            const profile = this.pendingProfile();
            const plan = this.pendingPlan();
            const status = this.status();
            if ((!plan && !profile) || !status || this.unavailable() || this.busy() || this.refreshedScope() !== this.scope()) return;
            untracked(() => {
                if (profile) {
                    this.pendingProfile.set(null);
                    this.chooseProfile(profile);
                    this.profileConsumed.emit();
                }
                if (plan) {
                    this.pendingPlan.set(null);
                    if (plan === 'animation') {
                        this.configureModule(plan);
                        afterNextRender(() => {
                            if (this.active() && this.expanded() === plan) {
                                this.stepFields()?.nativeElement.querySelector('select')?.focus();
                            }
                        }, {injector: this.injector});
                    } else {
                        this.change({...defaultDraft(), ...plan});
                        this.page.set('Setup');
                        this.review(recipe(this.draft()));
                    }
                    this.planConsumed.emit();
                }
            });
        });
        // The drawer can be mounted before it becomes active. Consume this request only after
        // readiness has been checked against the applied terrain, never a previous scene.
        effect(() => {
            const spawn = this.worldSpawn();
            const status = this.status();
            if (!spawn || !status || this.unavailable() || this.refreshedScope() !== this.scope()) return;
            untracked(() => {
                this.page.set('Setup');
                const selected: Step[] = steps.filter(step => step !== 'map' && (!status[step] || step === 'spawn'));
                const draft = this.draft();
                for (const step of ['npc', 'objective', 'supplies', 'animation'] as const) {
                    if (draft.steps.includes(step) && !status[step]) selected.push(step);
                }
                this.change({...placeOnWorld(draft, spawn), steps: selected});
                this.expanded.set('spawn');
                this.notice.set('Review the start position on the generated terrain. Select Review changes to keep the current map.');
                this.worldConfigured.emit();
            });
        });
    }

    focus(): void { this.title().nativeElement.focus(); }

    canLeaveProject(): boolean {
        if (this.gameplaySettings()?.canLeaveProject() === false) {
            this.navigate('Gameplay');
            return false;
        }
        if (this.expeditionSettings()?.canLeaveProject() === false) {
            this.navigate('Expedition');
            return false;
        }
        if (this.documents()?.canLeaveProject() === false) {
            this.navigate('Design');
            return false;
        }
        return !this.busy();
    }

    protected navigate(page: Page): void {
        if (page === 'Gameplay') this.showGameplay.set(true);
        if (page === 'Design') this.showDocs.set(true);
        if (page === 'Expedition') this.showExpedition.set(true);
        this.page.set(page);
        this.focus();
    }

    protected async refresh(explicit = true): Promise<void> {
        if (this.unavailable()) return;
        const scope = this.scope();
        const serial = ++this.serial;
        const current = () => !this.destroy.destroyed && serial === this.serial && scope === this.scope() && !this.unavailable();
        try {
            const status = await this.editor.gameBuilder<Status>('status', {});
            if (!current()) return;
            const previous = this.status();
            if (!previous) this.reset(status);
            else if (!this.busy() && !previous.map && status.map && this.draft().steps.includes('map') &&
                this.draft().steps.includes('spawn') && !this.draft().replace_map) {
                // Terrain may have been created in a different panel while Setup stayed mounted.
                // Keep the edited layout available, but don't build a room on top of the new ground.
                this.toggle('map', false);
                this.notice.set('Ground is available. Spawning will use it. Include Map again to add a layout.');
            }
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

    protected chooseProfile(id: string): void {
        const state = this.status();
        const preset = state?.profiles?.find(item => item.profile === id);
        if (!state || !preset || this.busy()) return;
        const selected = preset.steps.filter(step => !state[step] || step === 'camera' || step === 'player');
        const draft = state.map ? placeOnWorld(preset, state.player ? state.current.spawn : this.draft().spawn) : preset;
        this.change({...draft, steps: selected, player_key:state.player_key,
            input_asset: state.input ? state.current.input_asset : preset.input_asset});
        this.expanded.set(null);
        this.page.set('Setup');
        this.notice.set('Review the selected steps to use this profile. You can adjust any step first.');
    }

    protected toggle(step: Step, include: boolean): void {
        const selected = new Set(this.draft().steps);
        if (include) selected.add(step);
        else selected.delete(step);
        this.change({steps: this.allSteps.filter(key => selected.has(key))}, include ? step : undefined);
    }

    protected configure(step: Step): void {
        if (!this.allSteps.includes(step)) return;
        if (step === 'spawn') return this.configureModule(step);
        this.expanded.set(step);
        this.change({steps: [step]});
        this.navigate('Setup');
    }

    private npcUsesPlayer(draft: BuilderDraft): boolean {
        return draft.npc_companion || (draft.npc_patrol?.pause_distance ?? 0) > 0;
    }

    private moduleSteps(step: Step, status: Status, draft: BuilderDraft): Set<Step> {
        const selected = new Set<Step>([step]);
        const needsActor = step === 'npc' && this.npcUsesPlayer(draft);
        if (['camera','spawn','objective','supplies'].includes(step) || needsActor) {
            if (!status.player) selected.add('player');
        }
        if (['npc','spawn','objective','supplies'].includes(step) && !status.map) selected.add('map');
        if (!status.spawn && (needsActor || selected.has('player') && (selected.has('map') || status.map))) selected.add('spawn');
        return selected;
    }

    protected configureModule(step: Step): void {
        const status = this.status();
        if (!status) return;
        const selected = this.moduleSteps(step, status, this.draft());
        this.change({steps: this.allSteps.filter(item => selected.has(item))});
        this.expanded.set(step);
        this.navigate('Setup');
        if (selected.size > 1) {
            this.notice.set('Also included ' + this.draft().steps.filter(key => key !== step).map(key => labels[key]).join(', ') + '.');
        }
    }

    protected change(patch: Partial<BuilderDraft>, step?: Step): void {
        const previous = this.draft();
        const next = {...previous, ...patch};
        if (step && !next.steps.includes(step)) next.steps = [...next.steps, step];
        // Add prerequisites only when enabling the behavior. Subsequent edits must
        // respect manual selections and any other steps already in the review.
        const status = this.status();
        let message = '';
        const enablingSpawn = step === 'spawn' && !previous.steps.includes('spawn');
        const enablingCompanion = step === 'npc' && this.npcUsesPlayer(next) && !this.npcUsesPlayer(previous);
        if (step && status && (enablingSpawn || enablingCompanion)) {
            const needed = this.moduleSteps(step, status, next);
            const added = this.allSteps.filter(item => needed.has(item) && !next.steps.includes(item));
            if (added.length) {
                next.steps = this.allSteps.filter(item => needed.has(item) || next.steps.includes(item));
                message = 'Also included ' + added.map(item => labels[item]).join(', ') + '.';
            }
        }
        this.draft.set(next);
        this.preview.set(null);
        this.notice.set(message);
        this.error.set('');
    }

    protected openInputMap(mode: 'add' | 'edit'): void {
        const {input_asset, movement, jump_key} = this.draft();
        this.inputActionsRequested.emit({
            assetId: input_asset,
            workspaceGeneration: this.editor.workspaceGeneration(),
            addAction: mode === 'add',
            reservedKeys: [jump_key, ...(movement ? Object.values(movement) : [])],
        });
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
        return status[step] ? 'Ready' : (steps as readonly Step[]).includes(step) ? 'Incomplete' : 'Optional';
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

    protected single(step: Step): void {
        const status = this.status();
        if (!status) return;
        const draft = this.draft();
        if (step !== 'spawn') return this.review(recipe(draft, [step]));
        const selected = this.moduleSteps(step, status, draft);
        this.review(recipe(draft, this.allSteps.filter(item => selected.has(item))));
    }

    protected review(draft = recipe(this.draft()), proposalId?: string): void {
        const request = proposalId ? {draft, proposal_id: proposalId} : {draft};
        this.preview.set(null);
        void this.run(async current => {
            const scope = this.scope();
            const review = await this.editor.gameBuilder<Review>('preview', request);
            if (!current() || this.unavailable() || scope !== this.scope()) return;
            this.preview.set({scope, request, review});
            this.page.set('Setup');
            afterNextRender(() => {
                if (!this.unavailable() && this.preview()?.review === review && !this.stale()) {
                    this.reviewTitle()?.nativeElement.focus();
                }
            }, {injector: this.injector});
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
        const current = () => !this.destroy.destroyed && context === this.context();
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
