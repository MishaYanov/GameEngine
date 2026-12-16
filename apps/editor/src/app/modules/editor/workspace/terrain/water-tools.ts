import {DecimalField, DecimalInput} from '../../../../shared/decimal-input';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, signal, untracked} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import type {TerrainEditScope} from '../../../../core/editor/terrain.models';
import {MAX_WATER_POINTS, type WaterPreview, type WaterPreviewControl, type WatershedDraft, type WatershedPreview} from '../../../../core/editor/water.models';
import {SceneEditingService} from '../scene-editing.service';
import {buildWaterDraft, waterDraft, waterNumber, waterPoint, type WaterPointDraft} from './water-draft';

type WaterWorkflow = 'water' | 'watershed';
type Preview = {readonly kind: 'water'; readonly report: WaterPreview} |
    {readonly kind: 'watershed'; readonly report: WatershedPreview};
type PreviewLease = Preview & {readonly request: WaterPreviewControl; readonly generation: number};

function startingPoints(): readonly WaterPointDraft[] {
    return [waterPoint(0), waterPoint(1, [0, 0, 5]), waterPoint(2, [5, 0, 5])];
}

@Component({
    selector: 'editor-water-tools',
    imports: [DecimalField, DecimalInput, FormField, EditorIcon],
    host: {'[class.expanded-tool]': 'supported() && open()'},
    templateUrl: './water-tools.html',
    styleUrls: ['./terrain-tools.scss', './water-tools.scss'],
})
export class WaterTools {
    readonly blocked = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly lifetime = inject(DestroyRef);
    private readonly scope = computed(() => `${this.editor.workspaceGeneration()}:${this.editor.snapshot()?.active_scene_id ?? ''}`);
    private readonly previewLease = signal<PreviewLease | null>(null);
    protected readonly watershedJob = signal<{readonly request: TerrainEditScope; readonly generation: number} | null>(null);
    protected readonly cancellingJob = signal(false);
    private nextPointId = 3;
    private nextOutletId = 0;

    protected readonly supported = computed(() => this.editor.nativeAvailable &&
        !!this.editor.capabilities()?.component_types?.some(type => type.kind === 'water_surface'));
    protected readonly open = signal(false);
    protected readonly workflow = signal<WaterWorkflow>('water');
    protected readonly pending = signal<'load' | 'preview' | 'commit' | 'cancel' | null>(null);
    protected readonly error = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly surfaceKey = linkedSignal({source: this.scope, computation: () => ''});
    protected readonly surfaces = computed(() => this.editor.document()?.entities.filter(entity => entity.water_surface) ?? []);
    protected readonly textures = computed(() => this.editor.catalogueFiles().filter(asset => asset.kind === 'texture' && asset.asset_id));
    protected readonly settings = linkedSignal({source: this.scope, computation: () => waterDraft()});
    protected readonly fields = form(this.settings);
    protected readonly points = linkedSignal({source: this.scope, computation: startingPoints});
    protected readonly maxPoints = MAX_WATER_POINTS;
    protected readonly pointFields = ['x', 'y', 'z', 'width', 'speed'] as const;
    protected readonly tiles = computed(() => this.editor.document()?.entities.filter(entity => entity.terrain_tile?.enabled) ?? []);
    protected readonly watershedSettings = linkedSignal({source: this.scope, computation: () => ({
        terrain: '', erosion: false, talus: '30', strength: '0.5', iterations: '4',
    })});
    protected readonly watershedFields = form(this.watershedSettings);
    protected readonly outlets = linkedSignal({source: this.scope,
        computation: (): readonly {id: number; column: string; row: string}[] => []});
    protected readonly terrainKey = computed(() => {
        const tiles = this.tiles();
        const configured = this.watershedSettings().terrain;
        return tiles.find(tile => tile.key === configured)?.key ??
            tiles.find(tile => this.editor.selection().includes(tile.key))?.key ?? tiles[0]?.key ?? '';
    });
    private readonly water = computed(() => buildWaterDraft(this.settings(), this.points(), this.surfaceKey()));
    private readonly watershed = computed<WatershedDraft | null>(() => {
        const tile = this.terrainKey(), draft = this.watershedSettings();
        if (!tile) return null;
        const outlets: [number, number][] = [];
        for (const item of this.outlets()) {
            const column = waterNumber(item.column, 0, 0xffff_ffff), row = waterNumber(item.row, 0, 0xffff_ffff);
            if (column === null || row === null || !Number.isInteger(column) || !Number.isInteger(row)) return null;
            outlets.push([column, row]);
        }
        if (!draft.erosion) return {terrain_key: tile, erosion: null, outlets};
        const talus = waterNumber(draft.talus, 0, 89), strength = waterNumber(draft.strength, 0, 1);
        const iterations = waterNumber(draft.iterations, 1, 128);
        return talus === null || strength === null || iterations === null || !Number.isInteger(iterations) ? null : {
            terrain_key: tile, outlets, erosion: {talus_degrees: talus, strength, iterations},
        };
    });
    protected readonly preview = computed(() => {
        const lease = this.previewLease(), snapshot = this.editor.snapshot();
        return snapshot?.mode === 'edit' && lease && lease.generation === this.editor.workspaceGeneration() &&
            lease.request.scene_id === snapshot.active_scene_id && lease.request.expected_revision === snapshot.revision ? lease : null;
    });
    private readonly available = computed(() => this.supported() && !this.blocked() && !this.pending() &&
        this.editor.snapshot()?.mode === 'edit' && !this.viewport.authoringGesture() && !this.viewport.pending());
    protected readonly configurable = computed(() => this.available() && !this.preview());
    protected readonly canPreview = computed(() => this.configurable() && this.editing.ready() &&
        (this.workflow() === 'water' ? this.water() !== null : this.watershed() !== null));
    protected readonly canCommit = computed(() => this.available() && !!this.preview());

    constructor() {
        effect(() => {
            const active = this.previewLease();
            if (active && !this.preview()) untracked(() => this.previewLease.set(null));
        });
        this.lifetime.onDestroy(() => {
            const lease = this.previewLease();
            if (lease) void this.cancelOwned(lease).catch(() => undefined);
            const job = this.watershedJob();
            if (job) void this.editor.cancelWatershed(job.request, job.generation).catch(() => undefined);
        });
    }

    protected async toggle(): Promise<void> {
        if (this.pending()) return;
        if (this.open()) {
            if (this.preview() && !await this.cancel()) return;
            this.open.set(false);
            return;
        }
        this.open.set(true);
        const scope = this.scope();
        try { await this.editor.assets(); }
        catch (error: unknown) { if (this.current(scope) && this.open()) this.report(error); }
    }

    protected changeWorkflow(value: string): void {
        if (!this.configurable() || (value !== 'water' && value !== 'watershed')) return;
        this.workflow.set(value);
        this.error.set(null);
    }

    protected async loadSurface(select: HTMLSelectElement): Promise<void> {
        if (!this.configurable()) return;
        const key = select.value;
        select.value = this.surfaceKey();
        if (!key) {
            this.surfaceKey.set('');
            this.settings.set(waterDraft());
            this.points.set(startingPoints());
            this.nextPointId = 3;
            return;
        }
        const surface = this.surfaces().find(entity => entity.key === key), snapshot = this.editor.snapshot();
        if (!surface || !snapshot) return;
        const generation = this.editor.workspaceGeneration(), scene = snapshot.active_scene_id, scope = this.scope();
        await this.run('load', async () => {
            const stamp = await this.editor.authoringScope(generation);
            if (!this.current(scope)) return;
            const recipe = await this.editor.loadWaterRecipe(scene, key, stamp);
            if (!this.current(scope) || this.editor.snapshot()?.revision !== stamp.revision) return;
            this.settings.set(waterDraft(recipe, surface.name, surface.transform.position));
            const shape = recipe.shape;
            const points = shape.kind === 'river' ? shape.points.map((point, index) => waterPoint(index, point.position, point.width, point.speed))
                : shape.boundary.map(([x, z], index) => waterPoint(index, [x, shape.elevation, z]));
            this.points.set(points);
            this.nextPointId = points.length;
            this.surfaceKey.set(key);
        });
    }

    protected changePoint(id: number, field: typeof this.pointFields[number], value: string): void {
        this.points.update(points => points.map(point => point.id === id ? {...point, [field]: value} : point));
    }

    protected addPoint(): void {
        if (this.points().length >= MAX_WATER_POINTS) return;
        this.points.update(points => [...points, waterPoint(this.nextPointId++)]);
    }

    protected movePoint(index: number, step: -1 | 1): void {
        this.points.update(points => {
            const target = index + step;
            if (target < 0 || target >= points.length) return points;
            const next = [...points];
            [next[index], next[target]] = [next[target], next[index]];
            return next;
        });
    }

    protected removePoint(id: number): void {
        this.points.update(points => points.filter(point => point.id !== id));
    }

    protected setTerrain(terrain: string): void {
        this.watershedSettings.update(settings => ({...settings, terrain}));
    }

    protected addOutlet(): void {
        if (this.outlets().length >= 4096) return;
        this.outlets.update(outlets => [...outlets, {id: this.nextOutletId++, column: '0', row: '0'}]);
    }

    protected changeOutlet(id: number, axis: 'column' | 'row', value: string): void {
        this.outlets.update(outlets => outlets.map(outlet => outlet.id === id ? {...outlet, [axis]: value} : outlet));
    }

    protected removeOutlet(id: number): void {
        this.outlets.update(outlets => outlets.filter(outlet => outlet.id !== id));
    }

    protected async prepare(): Promise<void> {
        const scene = this.editor.snapshot()?.active_scene_id, scope = this.scope();
        if (!scene || !this.canPreview()) return;
        const generation = this.editor.workspaceGeneration(), workflow = this.workflow();
        const water = this.water(), watershed = this.watershed();
        await this.run('preview', async () => {
            const settled = await this.editing.withCommittedEdit(async () => {
                const stamp = await this.editor.authoringScope(generation);
                if (!this.current(scope)) return;
                const guard = {scene_id: scene, expected_generation: stamp.nativeGeneration, expected_revision: stamp.revision};
                let preview: Preview;
                if (workflow === 'water' && water) {
                    preview = {kind: workflow, report: await this.editor.previewWaterSurface({...guard, ...water}, generation)};
                } else if (workflow === 'watershed' && watershed) {
                    this.watershedJob.set({request: guard, generation});
                    try {
                        const report = await this.editor.previewWatershed({...guard, ...watershed}, generation);
                        if (this.cancellingJob()) {
                            await this.editor.cancelWatershed({...guard, draft_id: report.draft_id}, generation).catch(() => undefined);
                            return;
                        }
                        preview = {kind: workflow, report};
                    } catch (error: unknown) {
                        if (this.cancellingJob()) return;
                        throw error;
                    } finally {
                        this.watershedJob.set(null);
                        this.cancellingJob.set(false);
                    }
                } else return;
                const lease = {...preview, generation, request: {...guard, draft_id: preview.report.draft_id}};
                if (!this.current(scope) || this.editor.snapshot()?.revision !== stamp.revision) {
                    await this.cancelOwned(lease).catch(() => undefined);
                } else this.previewLease.set(lease);
            });
            if (!settled) throw new Error(this.editing.error() ?? 'Finish the current scene edit and try again.');
        });
    }

    protected async cancelCalculation(): Promise<void> {
        const job = this.watershedJob();
        if (!job || this.cancellingJob()) return;
        this.cancellingJob.set(true);
        try { await this.editor.cancelWatershed(job.request, job.generation); }
        catch { /* A completed late result is released by its token. */ }
    }

    protected async commit(): Promise<void> {
        const lease = this.preview();
        if (!lease || !this.canCommit()) return;
        await this.run('commit', async () => {
            if (lease.kind === 'water') {
                const snapshot = await this.editor.commitWaterSurface(lease.request, lease.generation);
                if (this.editor.workspaceGeneration() === lease.generation && snapshot.active_scene_id === lease.request.scene_id) {
                    const key = snapshot.selection.find(id => snapshot.document.entities.some(entity => entity.key === id && entity.water_surface));
                    if (key) this.surfaceKey.set(key);
                }
            } else await this.editor.commitWatershed(lease.request, lease.generation);
            this.previewLease.set(null);
        });
    }

    protected async cancel(): Promise<boolean> {
        const lease = this.preview();
        if (!lease || this.pending()) return false;
        return this.run('cancel', async () => {
            await this.cancelOwned(lease);
            this.previewLease.set(null);
        });
    }

    private cancelOwned(lease: PreviewLease): Promise<void> {
        return lease.kind === 'water' ? this.editor.cancelWaterPreview(lease.request, lease.generation)
            : this.editor.cancelWatershed(lease.request, lease.generation);
    }

    private async run(kind: 'load' | 'preview' | 'commit' | 'cancel', operation: () => Promise<void>): Promise<boolean> {
        const scope = this.scope();
        this.pending.set(kind);
        this.error.set(null);
        try {
            await operation();
            return this.current(scope);
        } catch (error: unknown) {
            if (this.current(scope)) this.report(error);
            return false;
        } finally {
            if (!this.lifetime.destroyed) this.pending.set(null);
        }
    }

    private current(scope: string): boolean {
        return !this.lifetime.destroyed && this.scope() === scope;
    }

    private report(error: unknown): void {
        this.error.set(error instanceof Error ? error.message : String(error));
    }
}
