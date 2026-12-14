import {computed, DestroyRef, effect, inject, Injectable, linkedSignal, signal, untracked} from '@angular/core';
import type {Blueprint, BlueprintSummary, BuilderDraft} from '../game-builder/game-builder.models';
import type {EditorSnapshot} from '../../../../core/editor/editor.models';
import {
    type WorldStarter,
    type BucketFile, type Library, type WorldFile, type WorldProposal, type WorldReview,
    type WorldStatus, blank, fromSketch, uid,
} from './world-builder.models';
import {WorldSession} from './world-session';

@Injectable()
export class WorldActions {
    private readonly state = inject(WorldSession);
    private readonly editor = this.state.editor;
    readonly library = linkedSignal({source: this.editor.workspaceGeneration, computation: (): Library => ({worlds: [], buckets: []})});
    readonly adoption = linkedSignal({source: this.state.scene, computation: (): BucketFile | null => null});
    readonly differences = computed(() => {
        const update = this.adoption()?.bucket;
        const current = update && this.state.byId(update.id);
        if (!current || !update) return [];
        const changes = [];
        if (current.kind !== update.kind) changes.push(current.kind + ' → ' + update.kind);
        for (const previous of current.entries) {
            const next = update.entries.find(item => item.id === previous.id);
            if (!next) changes.push('Remove ' + previous.asset);
            else {
                if (previous.asset !== next.asset || previous.mesh !== next.mesh) changes.push(previous.asset + ' → ' + next.asset);
                for (const key of ['weight','radius','scale','yaw','role','length','depth','floors'] as const) {
                    if (String(previous[key]) !== String(next[key])) changes.push(next.asset + ' · ' + key + ' ' + previous[key] + ' → ' + next[key]);
                }
            }
        }
        for (const added of update.entries) {
            if (!current.entries.some(item => item.id === added.id)) changes.push('Add ' + added.asset);
        }
        return changes;
    });
    readonly layouts = linkedSignal({source: this.editor.workspaceGeneration, computation: (): BlueprintSummary[] => []});
    readonly review = signal<WorldReview | null>(null);
    readonly viewing = signal(false);
    readonly busy = signal(false);
    readonly generating = signal(false);
    readonly live = linkedSignal({source: this.editor.workspaceGeneration, computation: () => false});
    readonly refreshing = signal(false);
    private readonly stamp = signal('');
    private readonly reviewed = signal<ReturnType<WorldSession['draft']>>(null);
    readonly stale = computed(() => !this.review() || this.reviewed()?.recipe !== this.state.draft()?.recipe ||
        this.stamp() !== this.state.scope() || this.state.isProposal() && this.state.status()?.pending?.id !== this.state.draft()?.proposal);
    private serial = 0;
    private job = '';
    private dead = false;
    private readonly knownBuckets = linkedSignal({source: this.editor.workspaceGeneration, computation: () => new Map<string, string>()});

    constructor() {
        // A completed stroke or control edit creates a new immutable recipe.
        // Keep the last result visible and discard superseded jobs, even during IPC.
        effect(onCleanup => {
            if (!this.live() || !this.state.status() || this.busy() || this.viewing() || this.state.isProposal()) return;
            const recipe = this.state.draft()?.recipe;
            const scope = this.state.scope();
            if (!recipe || !untracked(this.stale)) return;
            const timer = setTimeout(() => {
                if (this.live() && recipe === this.state.draft()?.recipe && scope === this.state.scope() &&
                    !this.busy() && !this.viewing() && this.stale()) void this.preview(true);
            }, 240);
            onCleanup(() => {
                clearTimeout(timer);
                if (untracked(this.refreshing)) this.cancel();
            });
        });
        let lastAttempt: string | null | undefined;
        effect(() => {
            const revision = this.state.revision();
            if (!this.state.status() || this.busy()) return;
            if (revision === this.state.history().applied) lastAttempt = undefined;
            else if (lastAttempt !== revision) {
                lastAttempt = revision;
                untracked(() => void this.refresh());
            }
        });
        inject(DestroyRef).onDestroy(() => {
            this.dead = true;
            this.cancel();
        });
        effect(() => {
            if (this.viewing() && this.stale()) untracked(() => void this.closeView().catch(error =>
                this.state.error.set(String(error))));
        });
    }

    async refresh(sketch?: BuilderDraft | null, proposal = false, starter?: WorldStarter): Promise<void> {
        await this.run(async current => {
            const revision = this.state.revision();
            const status = await this.editor.worldBuilder<WorldStatus>('status', {});
            if (!current()) return;
            this.state.status.set(status);
            const history = this.state.history();
            if (!this.state.draft()) this.state.load(status.current ?? status.forest, undefined, undefined, true);
            else if (history.applied !== undefined && revision !== history.applied) {
                this.resetReview();
                if (!history.dirty()) {
                    this.state.load(status.current ?? blank(status.forest), undefined, undefined, true);
                    this.state.notice.set('Restored the world from scene history.');
                } else {
                    this.state.notice.set('The applied world changed. Your unsaved drawing draft is preserved. Preview to compare.');
                }
            }
            history.applied = revision;
            if (starter && !proposal && !sketch) {
                if (history.dirty()) this.state.notice.set('Your unsaved draft is still open. Choose a starter in World to replace it.');
                else this.state.preset(starter);
            }
            if (sketch) this.state.load(fromSketch(status.forest, sketch));
            if (proposal && status.pending) this.loadProposal(status.pending);
            const results = await Promise.allSettled([
                this.editor.worldBuilder<Library>('library', {}),
                this.editor.gameBuilder<BlueprintSummary[]>('blueprints', {}),
                this.editor.assets(),
            ]);
            if (!current()) return;
            if (results[0].status === 'fulfilled') this.library.set(results[0].value);
            if (results[1].status === 'fulfilled') this.layouts.set(results[1].value);
            const error = results.find(result => result.status === 'rejected');
            if (error?.status === 'rejected') throw error.reason;
        });
    }

    async loadWorld(id?: string): Promise<void> {
        await this.run(async current => {
            const file = await this.editor.worldBuilder<WorldFile | null>(id ? 'read_world' : 'import_world', id ? {id} : {});
            if (!current() || !file) return;
            this.resetReview();
            this.state.load(file.recipe, file, undefined, !!file.hash);
            this.state.notice.set(file.missing.length ? 'Reconnect missing assets in Buckets.' : 'Blueprint loaded. Preview before applying.');
        });
    }

    async loadSketch(id: string): Promise<void> {
        await this.run(async current => {
            const file = await this.editor.gameBuilder<Blueprint>('read_blueprint', {id});
            if (!current()) return;
            this.resetReview();
            this.state.load(fromSketch(this.state.status()!.forest, file.draft));
        });
    }

    async saveWorld(copy = false): Promise<void> {
        const draft = this.state.draft();
        if (!draft || draft.proposal) return;
        const recipe = copy ? {...draft.recipe, id: uid(), name: draft.recipe.name + ' copy'} : draft.recipe;
        await this.run(async current => {
            const file = await this.editor.worldBuilder<WorldFile>('save_world', {
                recipe, description: draft.description, tags: draft.tags.split(',').map(t => t.trim()).filter(Boolean),
                ...(!copy && draft.source?.hash ? {expected_hash: draft.source.hash} : {}),
            });
            if (!current()) return;
            if (this.state.draft() === draft) {
                // Saving changes the recipe digest used by the host's approval check.
                this.resetReview();
                const saved = {...draft, recipe, source: {...file, recipe}, tags: file.tags.join(', ')};
                this.state.history().draft.set(saved);
                this.state.history().clean.set(saved);
            }
            this.state.notice.set('Saved ' + file.recipe.name + ' in the project library.');
            await this.reloadLibrary(current);
        });
    }

    async exportWorld(): Promise<void> {
        const file = this.state.draft()?.source;
        if (!file?.hash || !this.state.canExport()) return;
        await this.run(async current => {
            const saved = await this.editor.worldBuilder<boolean>('export_world', {id: file.recipe.id, expected_hash: file.hash});
            if (saved && current()) this.state.notice.set('Exported world blueprint.');
        });
    }

    async loadBucket(id: string): Promise<void> {
        await this.run(async current => {
            const file = await this.editor.worldBuilder<BucketFile>('read_bucket', {id});
            if (!current()) return;
            this.adoption.set(file);
            if (!this.state.byId(id) || !this.differences().length) this.adoptBucket();
        });
    }

    adoptBucket(): void {
        const file = this.adoption();
        if (!file) return;
        this.adoption.set(null);
        this.knownBuckets.update(hashes => new Map(hashes).set(file.bucket.id, file.hash));
        this.state.putBucket(file.bucket);
        this.state.notice.set(file.missing.length ? 'Reconnect missing sources before preview.' : 'Bucket loaded. Changes stay in this draft until you save.');
    }

    async saveBucket(): Promise<void> {
        const bucket = this.state.bucket();
        if (!bucket || this.state.isProposal()) return;
        const hash = this.knownBuckets().get(bucket.id);
        await this.run(async current => {
            const saved = await this.editor.worldBuilder<BucketFile>('save_bucket', {bucket, ...(hash ? {expected_hash: hash} : {})});
            if (!current()) return;
            this.knownBuckets.update(hashes => new Map(hashes).set(bucket.id, saved.hash));
            this.state.notice.set('Saved ' + bucket.name + ' for reuse in other worlds.');
            await this.reloadLibrary(current);
        });
    }

    loadProposal(proposal: WorldProposal): void {
        this.resetReview();
        this.state.load(proposal.world, undefined, proposal.id);
        this.state.page.set('Review');
        this.state.notice.set('Review the proposal in Preview. Your previous draft is available with Undo.');
    }

    async permission(allow: boolean): Promise<void> {
        await this.run(async current => {
            await this.editor.gameBuilder('proposals', {allow});
            if (!current()) return;
            this.state.status.update(s => s && {...s, allow_proposals: allow, pending: allow ? s.pending : null});
            if (!allow && this.state.isProposal()) this.leaveProposal();
        });
    }

    async dismiss(id: string): Promise<void> {
        await this.run(async current => {
            await this.editor.gameBuilder('dismiss', {id});
            if (!current()) return;
            this.state.status.update(s => s && {...s, pending: null});
            if (this.state.isProposal()) this.leaveProposal();
        });
    }

    leaveProposal(): void {
        this.resetReview();
        this.state.historyStep(false);
        this.state.history().future.set([]);
    }

    async preview(background = false): Promise<void> {
        if (this.busy()) return;
        const draft = this.state.draft();
        if (!draft || background && (draft.proposal || this.viewing())) return;
        if (this.refreshing()) this.cancel();
        const scope = this.state.scope();
        if (!background) this.state.page.set('Review');
        this.stamp.set('');
        this.generating.set(!background);
        const request = this.serial + 1;
        try {
            await this.run(async valid => {
                const current = () => valid() && (!background || this.live() &&
                    this.state.draft()?.recipe === draft.recipe && this.state.scope() === scope);
                await this.closeView();
                if (!current()) return;
                const {job_id} = await this.editor.worldBuilder<{job_id: string}>('preview', {
                    recipe: draft.recipe, ...(draft.proposal ? {proposal_id: draft.proposal} : {}),
                });
                if (!current()) {
                    this.release(job_id);
                    return;
                }
                this.job = job_id;
                while (current()) {
                    const report = await this.editor.worldBuilder<WorldReview>('poll', {job_id});
                    if (!current()) return;
                    if (report.state === 'failed') throw new Error(report.error || 'Generation failed.');
                    if (report.state === 'ready') {
                        this.reviewed.set(draft);
                        this.stamp.set(scope);
                        this.review.set(report);
                        const selected = this.state.selected();
                        if (selected) this.state.selected.set(report.placements.find(item => item.id === selected.id) ?? null);
                        return;
                    }
                    await new Promise(resolve => setTimeout(resolve, 60));
                }
            }, background);
        } finally {
            if (this.serial === request) this.generating.set(false);
        }
    }

    async apply(): Promise<void> {
        const report = this.review();
        if (!report || this.stale() || !this.job || report.blocked.length) return;
        const proposal = this.state.draft()?.proposal;
        await this.run(async current => {
            await this.closeView();
            if (!current()) return;
            await this.editor.worldBuilder<EditorSnapshot>('apply', {job_id: this.job, preview_hash: report.preview_hash,
                ...(proposal ? {proposal_id: proposal} : {})});
            if (!current()) return;
            this.job = '';
            this.resetReview();
            if (proposal) {
                this.state.status.update(s => s && {...s, pending: null});
                this.state.load(this.state.recipe(), undefined, undefined, true);
            }
            this.state.notice.set(report.batches > 1 ? 'Applied one batch. Preview again to review the next batch.' :
                'Applied to the scene. Save All to keep the changes. Editor Undo restores the previous scene.');
            this.state.history().applied = this.state.revision();
            this.state.history().clean.set(this.state.draft());
            this.state.page.set('World');
            this.state.status.update(s => s && {...s, current: this.state.recipe()});
        });
    }

    async toggleView(): Promise<void> {
        if (this.viewing()) return this.run(() => this.closeView());
        if (this.stale() || !this.job) return;
        await this.run(async current => {
            await this.editor.worldBuilder('view', {job_id: this.job});
            this.viewing.set(true);
            if (!current()) await this.closeView();
        });
    }

    cancel(): void {
        this.serial++;
        this.generating.set(false);
        this.refreshing.set(false);
        this.busy.set(false);
        if (this.viewing()) void this.closeView().catch(() => undefined);
        if (this.job) this.release(this.job);
        this.job = '';
        this.stamp.set('');
    }

    resetReview(): void {
        if (this.job) this.release(this.job);
        this.job = '';
        this.stamp.set('');
        this.review.set(null);
        this.reviewed.set(null);
    }

    private async closeView(): Promise<void> {
        if (!this.viewing()) return;
        this.viewing.set(false);
        await this.editor.worldBuilder('close_view', {});
    }

    private release(job_id: string): void {
        void this.editor.worldBuilder('cancel', {job_id}).catch(() => undefined);
    }

    private async reloadLibrary(current: () => boolean): Promise<void> {
        const list = await this.editor.worldBuilder<Library>('library', {});
        if (current()) this.library.set(list);
    }

    private async run(work: (current: () => boolean) => Promise<void>, background = false): Promise<void> {
        if (this.busy() || this.dead) return;
        if (this.refreshing()) this.cancel();
        const serial = ++this.serial;
        const scene = this.state.scene();
        const current = () => !this.dead && serial === this.serial && scene === this.state.scene();
        const indicator = background ? this.refreshing : this.busy;
        indicator.set(true);
        this.state.error.set('');
        if (!background) this.state.notice.set('');
        try {
            await work(current);
        } catch (error) {
            if (current()) {
                const message = error instanceof Error ? error.message : String(error);
                this.state.error.set(message);
                const drawing = this.state.draft()?.recipe.drawings.find(item => message.includes(item.id));
                if (drawing && !background) this.state.selectDrawing(drawing, drawing.points.find(p => message.includes(p.id))?.id);
            }
        } finally {
            if (serial === this.serial) indicator.set(false);
        }
    }
}
