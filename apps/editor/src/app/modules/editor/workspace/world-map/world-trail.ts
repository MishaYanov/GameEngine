import {DecimalInput} from '../../../../shared/decimal-input';
import {
    Component,
    computed,
    DestroyRef,
    effect,
    inject,
    input,
    linkedSignal,
    output,
    signal,
    untracked
} from '@angular/core';
import type {SceneId, Vec3} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {
    WorldClearReview,
    WorldTrail,
    WorldTrailDraft,
    WorldTrailReview
} from '../../../../core/editor/world-authoring.models';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

const MAX_TRAIL_POINTS = 128;

@Component({
    selector: 'editor-world-trail',
    imports: [DecimalInput, EditorIcon],
    templateUrl: './world-trail.html',
    styleUrl: './world-trail.scss',
})
export class WorldTrailTools {
    readonly worldId = input.required<SceneId>();
    readonly editable = input(false);
    readonly openAvailable = input(false);
    readonly closed = output<void>();
    readonly openWorldRequested = output<SceneId>();
    protected readonly pending = signal<'load' | 'preview' | 'save' | 'clearance' | 'apply-clearance' | null>(null);
    protected readonly error = signal<string | null>(null);
    protected readonly trails = signal<readonly WorldTrail[]>([]);
    protected readonly adding = signal(false);
    readonly placingPoints = this.adding.asReadonly();
    protected readonly maxPoints = MAX_TRAIL_POINTS;
    protected readonly draft = linkedSignal({
        source: this.worldId,
        computation: (world): WorldTrailDraft => ({
            world_id: world, name: 'Trail', points: [], width_metres: 4, foliage_clearance_metres: 10,
        }),
    });
    protected readonly clearanceCount = computed(() =>
        this.clearance()?.cells.reduce((sum, cell) => sum + cell.removals.length, 0) ?? 0,
    );
    protected readonly canPreview = computed(() => {
        const draft = this.draft();
        return this.editable() && !this.pending() && draft.name.trim().length > 0 && draft.points.length >= 2 &&
            draft.points.every(point => point.every(Number.isFinite)) &&
            Number.isFinite(draft.width_metres) && draft.width_metres > 0 &&
            Number.isFinite(draft.foliage_clearance_metres) && draft.foliage_clearance_metres >= 0;
    });
    private readonly editor = inject(EditorService);
    private readonly destroyed = signal(false);
    private readonly review = signal<{
        readonly draft: WorldTrailDraft;
        readonly result: WorldTrailReview;
        readonly generation: number;
        readonly revision: number;
    } | null>(null);
    protected readonly preview = computed(() => {
        const review = this.review();
        return review && review.draft === this.draft() && review.generation === this.editor.workspaceGeneration()
        && review.revision === this.editor.snapshot()?.revision ? review.result.preview : null;
    });
    readonly stroke = computed(() => ({
        points: this.preview()?.points ?? this.draft().points,
        reviewed: this.preview() !== null,
    }));
    private readonly clearReview = signal<{ draft: WorldTrailDraft; result: WorldClearReview } | null>(null);
    readonly clearance = computed(() => {
        const review = this.clearReview();
        return review && review.draft === this.draft()
        && review.result.workspaceGeneration === this.editor.workspaceGeneration()
        && review.result.request.expected_revision === this.editor.snapshot()?.revision ? review.result.preview : null;
    });
    private operationId = 0;

    constructor() {
        inject(DestroyRef).onDestroy(() => this.destroyed.set(true));
        effect(() => {
            const world = this.worldId();
            const generation = this.editor.workspaceGeneration();
            untracked(() => {
                this.reset();
                void this.load(world, generation);
            });
        });
    }

    addFromMap(position: Vec3): void {
        if (this.adding()) this.append(position);
    }

    protected append(position: Vec3 = [0, 0, 0]): void {
        if (!this.editable() || this.pending() || this.draft().points.length >= MAX_TRAIL_POINTS) return;
        this.error.set(null);
        this.draft.update(draft => ({...draft, points: [...draft.points, position]}));
    }

    protected coordinate(index: number, axis: 0 | 1 | 2, value: number): void {
        this.draft.update(draft => ({
            ...draft, points: draft.points.map((point, row) => {
                if (row !== index) return point;
                const updated: [number, number, number] = [...point];
                updated[axis] = value;
                return updated;
            })
        }));
    }

    protected remove(index: number): void {
        if (!this.editable() || this.pending()) return;
        this.draft.update(draft => ({...draft, points: draft.points.filter((_, row) => row !== index)}));
    }

    protected numbers(key: 'width_metres' | 'foliage_clearance_metres', value: number): void {
        this.draft.update(draft => ({...draft, [key]: value}));
    }

    protected name(value: string): void {
        this.draft.update(draft => ({...draft, name: value}));
    }

    protected choose(key: string): void {
        const trail = this.trails().find(candidate => candidate.object_key === key);
        this.reset();
        if (trail) this.draft.set({world_id: this.worldId(), ...trail});
    }

    protected async previewPath(): Promise<void> {
        if (!this.canPreview()) return;
        const draft = this.draft();
        const generation = this.editor.workspaceGeneration();
        const revision = this.editor.snapshot()?.revision;
        if (revision === undefined) return;
        const current = () => this.matchesScope(draft.world_id, generation) && draft === this.draft();
        this.adding.set(false);
        this.pending.set('preview');
        this.error.set(null);
        this.review.set(null);
        try {
            const result = await this.editor.previewWorldTrail(draft);
            if (current()) this.review.set({draft, result, generation, revision});
        } catch (error) {
            if (current()) this.report(error);
        } finally {
            if (this.matchesScope(draft.world_id, generation)) this.pending.set(null);
        }
    }

    protected async save(): Promise<void> {
        const review = this.review();
        if (!review || !this.preview() || !this.editable() || this.pending()) return;
        this.error.set(null);
        this.pending.set('save');
        const {draft, generation} = review;
        const existing = new Set(this.trails().map(trail => trail.object_key));
        const current = () => this.matchesScope(draft.world_id, generation);
        try {
            await this.editor.applyWorldTrail(review.result);
            if (!current()) return;
            this.review.set(null);
            await this.load(draft.world_id, generation);
            if (current()) {
                const matching = this.trails().find(trail =>
                    trail.object_key === draft.object_key || !existing.has(trail.object_key),
                );
                if (matching) this.choose(matching.object_key);
            }
        } catch (error) {
            if (current()) this.report(error);
        } finally {
            if (current()) this.pending.set(null);
        }
    }

    protected async reviewClearance(): Promise<void> {
        if (!this.canPreview()) return;
        const draft = this.draft();
        const generation = this.editor.workspaceGeneration();
        this.pending.set('clearance');
        this.error.set(null);
        this.clearReview.set(null);
        try {
            const result = await this.editor.previewWorldClear(draft);
            if (this.matchesScope(draft.world_id, generation) && draft === this.draft()) {
                this.clearReview.set({draft, result});
            }
        } catch (error) {
            if (this.matchesScope(draft.world_id, generation)) this.report(error);
        } finally {
            if (this.matchesScope(draft.world_id, generation)) this.pending.set(null);
        }
    }

    protected async applyClearance(): Promise<void> {
        const review = this.clearReview();
        if (!review || !this.clearanceCount() || !this.editable() || this.pending()) return;
        const {draft, result} = review;
        const current = () => this.matchesScope(draft.world_id, result.workspaceGeneration);
        this.pending.set('apply-clearance');
        this.error.set(null);
        try {
            await this.editor.applyWorldClear(result);
            if (current()) this.clearReview.set(null);
        } catch (error) {
            if (current()) this.report(error);
        } finally {
            if (current()) this.pending.set(null);
        }
    }

    private async load(world: SceneId, generation: number): Promise<void> {
        const id = ++this.operationId;
        const current = () => id === this.operationId && this.matchesScope(world, generation);
        this.pending.set('load');
        this.trails.set([]);
        try {
            const trails = await this.editor.listWorldTrails(world);
            if (current()) this.trails.set(trails);
        } catch (error) {
            if (current()) this.report(error);
        } finally {
            if (current()) this.pending.set(null);
        }
    }

    private reset(): void {
        this.review.set(null);
        this.error.set(null);
        this.adding.set(false);
        this.draft.update(draft => ({
            world_id: draft.world_id, name: 'Trail', points: [],
            width_metres: 4, foliage_clearance_metres: 10
        }));
    }

    private matchesScope(world: SceneId, generation: number): boolean {
        return !this.destroyed() && world === this.worldId() && generation === this.editor.workspaceGeneration();
    }

    private report(error: unknown): void {
        this.error.set(error instanceof Error ? error.message : String(error));
    }
}
