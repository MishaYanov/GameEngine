import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, effect, inject, input, output, signal, untracked} from '@angular/core';
import type {SceneId, Vec3} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {
    FoliageDraft,
    FoliagePaletteEntry,
    FoliagePreview,
    FoliageReview,
} from '../../../../core/editor/world-authoring.models';

interface BrushSettings {
    readonly radius: number;
    readonly count: number;
    readonly seed: number;
    readonly spacing: number;
    readonly minScale: number;
    readonly maxScale: number;
    readonly minYaw: number;
    readonly maxYaw: number;
    readonly trunkCollider: boolean;
}

const DEFAULT_BRUSH: BrushSettings = {
    radius: 20, count: 25, seed: 17, spacing: 2,
    minScale: 0.7, maxScale: 1.2, minYaw: -180, maxYaw: 180, trunkCollider: false,
};

@Component({
    selector: 'editor-foliage-tools',
    imports: [DecimalInput],
    templateUrl: './foliage-tools.html',
    styleUrl: './foliage-tools.scss',
})
export class FoliageTools {
    readonly sceneId = input.required<SceneId>();
    readonly center = input.required<Vec3>();
    readonly previewChanged = output<FoliagePreview | null>();
    readonly agentReviewRequested = output<FoliageReview>();
    protected readonly brush = signal(DEFAULT_BRUSH);
    protected readonly mode = signal<'paint' | 'erase'>('paint');
    protected readonly palette = signal<readonly FoliagePaletteEntry[]>([]);
    protected readonly models = signal<readonly { id: string; label: string; meshIndex?: number }[]>([]);
    protected readonly modelToAdd = signal('');
    protected readonly pending = signal<'catalog' | 'preview' | 'apply' | null>(null);
    protected readonly error = signal<string | null>(null);
    protected readonly result = signal<string | null>(null);
    protected readonly draft = computed<FoliageDraft>(() => {
        const brush = this.brush();
        const [x, , z] = this.center();
        return {
            scene_id: this.sceneId(), center_xz: [x, z], radius_metres: brush.radius,
            operation: this.mode() === 'erase' ? {kind: 'erase'} : {
                kind: 'paint', seed: brush.seed, count: brush.count,
                minimum_spacing_metres: brush.spacing, scale_range: [brush.minScale, brush.maxScale],
                yaw_range_degrees: [brush.minYaw, brush.maxYaw], palette: this.palette(),
                trunk_collider: brush.trunkCollider,
            },
        };
    });
    private readonly editor = inject(EditorService);
    private readonly reviewState = signal<FoliageReview | null>(null);
    protected readonly review = computed(() => {
        const result = this.reviewState();
        const revision = this.editor.snapshot()?.revision;
        if (!result || result.workspaceGeneration !== this.editor.workspaceGeneration() ||
            result.request.expected_revision !== revision) return null;
        const {expected_generation, expected_revision, ...request} = result.request;
        return JSON.stringify(request) === JSON.stringify(this.draft()) ? result : null;
    });
    private previewRequest = 0;

    constructor() {
        effect(() => {
            const preview = this.review()?.preview ?? null;
            untracked(() => this.previewChanged.emit(preview));
        });
    }

    protected async loadAssets(open: boolean): Promise<void> {
        if (!open || this.pending() || this.models().length) return;
        const generation = this.editor.workspaceGeneration();
        this.pending.set('catalog');
        this.error.set(null);
        try {
            const assets = await this.editor.assets();
            if (generation !== this.editor.workspaceGeneration()) return;
            this.models.set(assets.flatMap(asset => {
                const id = asset.asset_id;
                if (!id || (asset.kind && asset.kind !== 'model')) return [];
                if (!asset.meshes?.length) return [{id, label: asset.path}];
                return asset.meshes.map(mesh => ({
                    id, label: asset.path + ' · ' + mesh.name, meshIndex: mesh.index,
                }));
            }));
        } catch (cause) {
            this.error.set(errorText(cause));
        } finally {
            this.pending.set(null);
        }
    }

    protected setNumber(field: Exclude<keyof BrushSettings, 'trunkCollider'>, value: number): void {
        this.brush.update(brush => ({...brush, [field]: value}));
    }

    protected setTrunkCollider(value: boolean): void {
        this.brush.update(brush => ({...brush, trunkCollider: value}));
    }

    protected getAssetIndex(model: { id: string; meshIndex?: number }): string {
        return model.id + ':' + (model.meshIndex ?? '');
    }

    protected addModel(): void {
        const model = this.models().find(entry => this.getAssetIndex(entry) === this.modelToAdd());
        if (!model || this.palette().length >= 8 ||
            this.palette().some(entry => entry.asset_id === model.id && entry.mesh_index === model.meshIndex)) return;
        this.palette.update(palette => [...palette, {
            asset_id: model.id, mesh_index: model.meshIndex, weight: 1,
        }]);
    }

    protected label(entry: FoliagePaletteEntry): string {
        return this.models().find(model => model.id === entry.asset_id && model.meshIndex === entry.mesh_index)?.label
            ?? entry.asset_id;
    }

    protected removeModel(index: number): void {
        this.palette.update(palette => palette.filter((_, current) => current !== index));
    }

    protected weight(index: number, value: number): void {
        this.palette.update(palette => palette.map((entry, current) => current === index ? {
            ...entry,
            weight: value
        } : entry));
    }

    protected async preview(): Promise<void> {
        if (this.pending()) return;
        const draft = this.draft();
        const request = ++this.previewRequest;
        this.reviewState.set(null);
        this.result.set(null);
        this.error.set(null);
        this.pending.set('preview');
        try {
            const review = await this.editor.previewFoliage(draft);
            if (request === this.previewRequest && draft === this.draft()) this.reviewState.set(review);
        } catch (cause) {
            this.error.set(errorText(cause));
        } finally {
            this.pending.set(null);
        }
    }

    protected async apply(): Promise<void> {
        const review = this.review();
        if (!review || this.pending() || (!review.preview.placements.length && !review.preview.removals.length)) return;
        this.error.set(null);
        this.pending.set('apply');
        try {
            await this.editor.applyFoliage(review);
            const placed = review.preview.placements.length;
            this.result.set(placed ? 'Placed ' + placed + ' foliage instances. Undo reverses this stroke.'
                : 'Removed ' + review.preview.removals.length + ' foliage instances. Undo reverses this stroke.');
            this.reviewState.set(null);
        } catch (cause) {
            this.reviewState.set(null);
            this.error.set(errorText(cause));
        } finally {
            this.pending.set(null);
        }
    }

    protected cancel(): void {
        if (this.pending() === 'apply') return;
        this.previewRequest++;
        this.reviewState.set(null);
        this.error.set(null);
        this.result.set(null);
    }
}

function errorText(cause: unknown): string {
    return cause instanceof Error ? cause.message : String(cause);
}

