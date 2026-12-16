import {DecimalField, DecimalInput, DecimalValidation} from '../../../../shared/decimal-input';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, signal, untracked} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {
    type BiomePreview, type BiomePreviewControl, type BiomeRegenerationDraft, type BiomeRule,
    MAX_BIOME_CELLS, MAX_BIOME_EXCLUSION_AREAS, MAX_BIOME_PALETTE,
} from '../../../../core/editor/biome.models';
import {validCatalogAssetId} from '../../../../core/editor/editor-components';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {biomeBounds, biomeExclusionAreas, biomeMeshKey, biomeRuleFields, type BiomeExclusionFields,
    type BiomeMeshOption, type BiomePaletteDraft, buildBiomeRule} from './biome-draft';

interface BiomeReview {
    readonly report: BiomePreview;
    readonly request: BiomePreviewControl;
    readonly workspaceGeneration: number;
}

@Component({
    selector: 'editor-biome-tools',
    imports: [DecimalField, DecimalValidation, DecimalInput, FormField, EditorIcon],
    host: {'[class.expanded-tool]': 'supported() && open()'},
    templateUrl: './biome-tools.html',
    styleUrls: ['./terrain-tools.scss', './biome-tools.scss'],
})
export class BiomeTools {
    readonly blocked = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly lifetime = inject(DestroyRef);
    private readonly context = computed(() => `${this.editor.workspaceGeneration()}:${this.editor.snapshot()?.active_scene_id ?? ''}`);
    private readonly review = signal<BiomeReview | null>(null);
    private nextPaletteId = 0;
    private nextExclusionId = 0;

    protected readonly supported = computed(() => this.editor.nativeAvailable && this.editor.capabilities()?.biome_authoring === true);
    protected readonly open = signal(false);
    protected readonly pending = signal<'load' | 'publish' | 'preview' | 'commit' | 'cancel' | 'keep' | null>(null);
    protected readonly error = linkedSignal({source: this.context, computation: (): string | null => null});
    protected readonly status = linkedSignal({source: this.context, computation: (): string | null => null});
    protected readonly ruleSettings = linkedSignal({source: this.context, computation: () => biomeRuleFields()});
    protected readonly surfaceLayers = computed(() => {
        const names = new Map(this.editor.snapshot()?.project.physics_layers?.layers.map(layer => [layer.bit, layer.label]));
        const mask = Number(this.ruleSettings().layers);
        return Array.from({length: 32}, (_, bit) => ({
            bit, label: names.get(bit) ?? (bit === 0 ? 'Default' : 'Layer ' + bit),
            checked: (mask & (1 << bit)) !== 0,
        }));
    });
    protected readonly layerSummary = computed(() => {
        const selected = this.surfaceLayers().filter(layer => layer.checked);
        if (selected.length === 32) return 'All layers';
        if (!selected.length) return 'Select at least one layer';
        return selected.length <= 2 ? selected.map(layer => layer.label).join(', ') : selected.length + ' layers';
    });

    protected setLayerMask(value: number): void {
        this.ruleSettings.update(fields => ({...fields, layers: String(value >>> 0)}));
    }

    protected toggleLayer(bit: number): void {
        this.setLayerMask(Number(this.ruleSettings().layers) ^ (1 << bit));
    }

    protected readonly ruleFields = form(this.ruleSettings);
    protected readonly palette = linkedSignal({source: this.context, computation: (): readonly BiomePaletteDraft[] => []});
    private readonly revision = linkedSignal({source: this.context,
        computation: (): {readonly id: string; readonly rule: BiomeRule} | null => null});
    protected readonly revisionId = computed(() => this.revision()?.id ?? '');
    protected readonly requiresDrainage = computed(() => this.revision()?.rule.moisture != null);
    private readonly drainSelection = linkedSignal({source: this.revisionId, computation: () => ''});
    protected readonly drainageId = this.drainSelection.asReadonly();
    private readonly latestSave = linkedSignal({source: this.context, computation: () => ''});
    protected readonly references = computed(() => {
        const assets = this.editor.catalogueFiles().filter(asset => asset.kind === 'biome_rule' && validCatalogAssetId(asset.asset_id));
        const saved = this.latestSave();
        return saved && !assets.some(asset => asset.asset_id === saved)
            ? [...assets, {path: `New revision ${saved}`, asset_id: saved}] : assets;
    });
    protected readonly drainages = computed(() => this.editor.catalogueFiles().filter(asset =>
        asset.kind === 'terrain_drainage' && validCatalogAssetId(asset.asset_id)));
    protected readonly meshes = computed<readonly BiomeMeshOption[]>(() => this.editor.modelAssets()?.flatMap(asset => {
        const model = asset.asset_id;
        return validCatalogAssetId(model) && (!asset.kind || asset.kind === 'model')
            ? (asset.meshes ?? []).filter(mesh => validCatalogAssetId(mesh.id)).map(mesh => ({
                choice: biomeMeshKey(model, mesh.id), model, mesh: mesh.id, label: `${asset.name} / ${mesh.name}`,
            })) : [];
    }) ?? []);
    protected readonly paletteLimit = MAX_BIOME_PALETTE;
    protected readonly cellLimit = MAX_BIOME_CELLS;
    protected readonly targetMode = linkedSignal({source: this.context, computation: (): 'area' | 'cells' => 'area'});
    protected readonly boundsSettings = linkedSignal({source: this.context, computation: () => ({
        minX: '0', minY: '-10', minZ: '0', maxX: '10', maxY: '10', maxZ: '10',
    })});
    protected readonly boundsFields = form(this.boundsSettings);
    protected readonly cellsSelected = linkedSignal({source: this.context, computation: (): readonly string[] => []});
    protected readonly replaceExclusions = linkedSignal({source: this.context, computation: () => false});
    protected readonly exclusions = linkedSignal({source: this.context, computation: (): readonly BiomeExclusionFields[] => []});
    protected readonly exclusionLimit = MAX_BIOME_EXCLUSION_AREAS;
    protected readonly exclusionInputs = [
        {key: 'minX', label: 'minimum X'}, {key: 'minZ', label: 'minimum Z'},
        {key: 'maxX', label: 'maximum X'}, {key: 'maxZ', label: 'maximum Z'},
    ] as const;
    protected readonly worldCells = computed(() => {
        const snapshot = this.editor.snapshot();
        return snapshot?.project.world_regions?.filter(region => region.world === snapshot.active_scene_id) ?? [];
    });
    protected readonly activeCell = computed(() => {
        const snapshot = this.editor.snapshot();
        return snapshot?.project.world_regions?.some(region => region.scene === snapshot.active_scene_id) ?? false;
    });
    protected readonly selectedGenerated = computed(() => {
        const selection = this.editor.selection();
        return selection.length === 1 ? this.editor.document()?.entities.find(entity =>
            entity.key === selection[0] && entity.biome_provenance) ?? null : null;
    });
    private readonly draftRule = computed(() => buildBiomeRule(this.ruleSettings(), this.palette(), this.meshes()));
    protected readonly preview = computed(() => {
        const review = this.review(), snapshot = this.editor.snapshot();
        return snapshot?.mode === 'edit' && review && review.workspaceGeneration === this.editor.workspaceGeneration() &&
            review.request.scene_id === snapshot.active_scene_id && review.request.expected_revision === snapshot.revision ? review : null;
    });
    private readonly available = computed(() => this.supported() && !this.blocked() && !this.pending() &&
        this.editor.snapshot()?.mode === 'edit' && !this.viewport.authoringGesture() && !this.viewport.pending());
    protected readonly configurable = computed(() => this.available() && !this.preview());
    protected readonly canSave = computed(() => this.configurable() && this.editing.ready() && !!this.draftRule());
    private readonly generationDraft = computed<BiomeRegenerationDraft | null>(() => {
        const world = this.editor.snapshot()?.active_scene_id, revision = this.revision();
        if (!world || !revision || this.activeCell()) return null;
        const drainage = this.requiresDrainage() ? this.drainSelection() : null;
        if (drainage !== null && !this.drainages().some(asset => asset.asset_id === drainage)) return null;
        const exclusionAreas = this.replaceExclusions() ? biomeExclusionAreas(this.exclusions()) : undefined;
        if (exclusionAreas === null) return null;
        const options = {world, rule_revision: revision.id, drainage,
            ...(exclusionAreas === undefined ? {} : {exclusion_areas: exclusionAreas})};
        if (this.targetMode() === 'cells') {
            const cell_ids = this.cellsSelected();
            return cell_ids.length > 0 && cell_ids.every(id => this.worldCells().some(cell => cell.scene === id))
                ? {...options, cell_ids, bounds: null} : null;
        }
        const bounds = biomeBounds(this.boundsSettings());
        return bounds ? {...options, cell_ids: [], bounds} : null;
    });
    protected readonly canPreview = computed(() => this.configurable() && this.editing.ready() && !!this.generationDraft());
    protected readonly canCommit = computed(() => this.available() && !!this.preview());
    protected readonly canKeep = computed(() => this.configurable() && this.editing.ready() && !!this.selectedGenerated());

    constructor() {
        effect(() => {
            if (this.review() && !this.preview()) untracked(() => this.review.set(null));
        });
        this.lifetime.onDestroy(() => {
            const review = this.review();
            if (review) void this.editor.cancelBiome(review.request, review.workspaceGeneration).catch(() => undefined);
        });
    }

    protected async toggle(): Promise<void> {
        if (this.pending()) return;
        if (this.open()) {
            if (this.preview() && !await this.cancel()) return;
            this.open.set(false);
        } else {
            this.open.set(true);
            const context = this.context();
            try { await this.editor.assets(); }
            catch (error: unknown) { if (this.isCurrent(context)) this.report(error); }
        }
    }

    protected startNewRule(): void {
        if (!this.configurable()) return;
        this.revision.set(null);
        this.ruleSettings.set(biomeRuleFields());
        this.palette.set([]);
        this.error.set(null);
        this.status.set(null);
    }

    protected async chooseRevision(select: HTMLSelectElement): Promise<void> {
        if (!this.configurable()) return;
        const id = select.value;
        select.value = this.revisionId();
        const sceneId = this.editor.snapshot()?.active_scene_id;
        if (!sceneId || !this.references().some(asset => asset.asset_id === id)) return;
        const generation = this.editor.workspaceGeneration(), context = this.context();
        await this.run('load', async () => {
            const scope = await this.editor.authoringScope(generation);
            const rule = await this.editor.loadBiomeRule(sceneId, id, scope);
            if (!this.isCurrent(context) || this.editor.snapshot()?.revision !== scope.revision) return;
            this.revision.set({id, rule});
            this.ruleSettings.set(biomeRuleFields(rule));
            this.palette.set(rule.palette.map(item => ({id: this.nextPaletteId++,
                choice: biomeMeshKey(item.model, item.mesh), weight: String(item.weight)})));
        });
    }

    protected addMesh(): void {
        if (!this.configurable() || this.palette().length >= MAX_BIOME_PALETTE) return;
        const mesh = this.meshes().find(item => !this.palette().some(row => row.choice === item.choice));
        if (mesh) this.palette.update(rows => [...rows, {id: this.nextPaletteId++, choice: mesh.choice, weight: '1'}]);
    }

    protected changeMesh(id: number, field: 'choice' | 'weight', value: string): void {
        if (!this.configurable()) return;
        this.palette.update(rows => rows.map(row => row.id === id ? {...row, [field]: value} : row));
    }

    protected removeMesh(id: number): void {
        if (!this.configurable()) return;
        this.palette.update(rows => rows.filter(row => row.id !== id));
    }

    protected changeTarget(value: string): void {
        if (this.configurable() && (value === 'area' || (value === 'cells' && this.worldCells().length))) {
            this.targetMode.set(value);
        }
    }

    protected chooseCell(id: string, checked: boolean): void {
        if (!this.configurable() || !this.worldCells().some(cell => cell.scene === id)) return;
        this.cellsSelected.update(cells => checked && !cells.includes(id) && cells.length < MAX_BIOME_CELLS ? [...cells, id]
            : checked ? cells : cells.filter(cell => cell !== id));
    }

    protected chooseDrainage(id: string): void {
        if (this.configurable() && (!id || this.drainages().some(asset => asset.asset_id === id))) this.drainSelection.set(id);
    }

    protected setExclusionReplacement(replace: boolean): void {
        if (this.configurable()) this.replaceExclusions.set(replace);
    }

    protected addExclusion(): void {
        if (!this.configurable() || this.exclusions().length >= MAX_BIOME_EXCLUSION_AREAS) return;
        this.exclusions.update(areas => [...areas, {id: this.nextExclusionId++, minX: '0', minZ: '0', maxX: '1', maxZ: '1'}]);
    }

    protected changeExclusion(id: number, key: typeof this.exclusionInputs[number]['key'], value: string): void {
        if (this.configurable()) this.exclusions.update(areas => areas.map(area => area.id === id ? {...area, [key]: value} : area));
    }

    protected removeExclusion(id: number): void {
        if (this.configurable()) this.exclusions.update(areas => areas.filter(area => area.id !== id));
    }

    protected async publish(): Promise<void> {
        const rule = this.draftRule();
        if (!rule || !this.canSave()) return;
        await this.edit('publish', async (sceneId, scope, context) => {
            const result = await this.editor.publishBiomeRule({scene_id: sceneId, expected_generation: scope.nativeGeneration,
                expected_revision: scope.revision, rule}, scope.workspaceGeneration);
            if (!this.isCurrent(context)) return;
            this.latestSave.set(result.asset_id);
            this.revision.set({id: result.asset_id, rule});
            this.status.set('Saved biome rule revision.');
            await this.editor.assets().catch(() => undefined);
        });
    }

    protected async prepare(): Promise<void> {
        const draft = this.generationDraft();
        if (!draft || !this.canPreview()) return;
        await this.edit('preview', async (sceneId, scope, context) => {
            const guard = {expected_generation: scope.nativeGeneration, expected_revision: scope.revision};
            const report = await this.editor.previewBiome({...guard, draft}, scope.workspaceGeneration);
            const request = {scene_id: sceneId, ...guard, draft_id: report.draft_id};
            if (this.isCurrent(context) && this.editor.snapshot()?.revision === scope.revision) {
                this.review.set({report, request, workspaceGeneration: scope.workspaceGeneration});
            } else await this.editor.cancelBiome(request, scope.workspaceGeneration).catch(() => undefined);
        });
    }

    protected async commit(): Promise<void> {
        const review = this.preview();
        if (!review || !this.canCommit()) return;
        await this.run('commit', async () => {
            await this.editor.commitBiome(review.request, review.workspaceGeneration);
            this.review.set(null);
            this.status.set('Applied biome regeneration.');
        });
    }

    protected async cancel(): Promise<boolean> {
        const review = this.preview();
        if (!review || this.pending()) return false;
        return this.run('cancel', async () => {
            await this.editor.cancelBiome(review.request, review.workspaceGeneration);
            this.review.set(null);
        });
    }

    protected async keepManual(): Promise<void> {
        const entity = this.selectedGenerated();
        if (!entity || !this.canKeep()) return;
        await this.edit('keep', async (sceneId, scope, context) => {
            if (this.selectedGenerated()?.key !== entity.key) return;
            await this.editor.keepBiomeFoliage({scene_id: sceneId, expected_generation: scope.nativeGeneration,
                expected_revision: scope.revision, key: entity.key}, scope.workspaceGeneration);
            if (this.isCurrent(context)) this.status.set(`Kept ${entity.name} as manual foliage.`);
        });
    }

    private async edit(kind: 'publish' | 'preview' | 'keep', operation: (scene: string, scope: WorkspaceAssetScope, context: string) => Promise<void>): Promise<void> {
        const scene = this.editor.snapshot()?.active_scene_id, context = this.context();
        const generation = this.editor.workspaceGeneration();
        if (!scene) return;
        await this.run(kind, async () => {
            const settled = await this.editing.withCommittedEdit(async () => {
                const scope = await this.editor.authoringScope(generation);
                if (this.isCurrent(context)) await operation(scene, scope, context);
            });
            if (!settled) throw new Error(this.editing.error() ?? 'Finish the current scene edit and try again.');
        });
    }

    private async run(kind: 'load' | 'publish' | 'preview' | 'commit' | 'cancel' | 'keep', operation: () => Promise<void>): Promise<boolean> {
        const context = this.context();
        this.pending.set(kind);
        this.error.set(null);
        this.status.set(null);
        try { await operation(); return this.isCurrent(context); }
        catch (error: unknown) { if (this.isCurrent(context)) this.report(error); return false; }
        finally { if (!this.lifetime.destroyed) this.pending.set(null); }
    }

    private isCurrent(context: string): boolean { return !this.lifetime.destroyed && context === this.context(); }

    private report(error: unknown): void { this.error.set(error instanceof Error ? error.message : String(error)); }
}
