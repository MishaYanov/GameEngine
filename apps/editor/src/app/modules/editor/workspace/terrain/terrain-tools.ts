import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {ActionError} from '../../components/action-error/action-error';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {Component, computed, DestroyRef, effect, ElementRef, inject, input, linkedSignal, output, signal, untracked, viewChild} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {formatInspectorNumber, parseF32} from '../../../../core/editor/authoring-number';
import {CommandBuilder, type SceneId} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {WorldRegion} from '../../../../core/editor/scene-flow.models';
import type {TerrainBrush, TerrainBrushOperation, TerrainTileDraft, TerrainTileEdge} from '../../../../core/editor/terrain.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {linearColorFromHex, linearColorToHex} from '../scene-actions/linear-color-field';
import {SceneEditingService} from '../scene-editing.service';
import type {Point} from '../game-builder/game-builder.models';

const layerFields = ['layer1', 'layer2', 'layer3', 'layer4'] as const;
type TileLayout = 'flat' | 'cell' | 'neighbor';

// The host stores horizontal origin and sample spacing in multiples of 1/128 m.
const placementUnits = 128;
function halfSpan(samples: number, spacing: number): number {
    return (samples - 1) * Math.round(spacing * placementUnits) / (2 * placementUnits);
}

// Choose the densest exact fit so independently created cells meet at the boundary.
function fitTerrainAxis(min: number, max: number): {samples: number; spacing: number} | null {
    const units = placementUnits;
    const span = (max - min) * units;
    if (Math.abs(min) > 100_000 || Math.abs(max) > 100_000 || !Number.isInteger(min * units) ||
        !Number.isInteger(max * units) || span < 16 || span > units * 16 * 128) return null;
    for (let intervals = 128; intervals >= 1; intervals--) {
        const spacing = span / intervals;
        if (Number.isInteger(spacing) && spacing >= 16 && spacing <= 16 * units) {
            return {samples: intervals + 1, spacing: spacing / units};
        }
    }
    return null;
}

function numberInRange(draft: string, min: number, max: number): number | null {
    const value = parseF32(draft);
    return value !== null && value >= min && value <= max ? value : null;
}

@Component({
    selector: 'editor-terrain-tools',
    imports: [ActionError, DecimalField, DecimalValidation, FormField, EditorIcon],
    host: {'[class.expanded-tool]': 'supported() && open()'},
    templateUrl: './terrain-tools.html',
    styleUrl: './terrain-tools.scss',
})
export class TerrainTools {
    readonly blocked = input(false);
    readonly targetCell = input<SceneId | null>(null);
    readonly worldTerrainRequested = output<SceneId>();
    readonly gameSetupRequested = output<Point | null>();
    readonly saveRequested = output<void>();
    private readonly trigger = viewChild<ElementRef<HTMLButtonElement>>('terrainTrigger');
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly lifetime = inject(DestroyRef);

    protected readonly supported = computed(() => this.editor.nativeAvailable &&
        !!this.editor.capabilities()?.component_types?.some(type => type.kind === 'terrain_tile'));
    protected readonly open = linkedSignal({source: this.targetCell, computation: target => target !== null});
    protected readonly pending = signal<'create' | 'tint' | 'begin' | 'commit' | 'cancel' | null>(null);
    private readonly scope = computed(() => `${this.editor.workspaceGeneration()}:${this.editor.snapshot()?.active_scene_id ?? ''}`);
    private readonly targetScope = computed(() => `${this.scope()}:${this.targetCell() ?? ''}`);
    protected readonly error = linkedSignal({source: this.targetScope, computation: (): string | null => null});
    protected readonly layers = layerFields;
    protected readonly displayNumber = formatInspectorNumber;
    protected readonly textures = computed(() => this.editor.catalogueFiles().filter(asset =>
        asset.kind === 'texture' && asset.asset_id && asset.path.toLowerCase().endsWith('.png')));
    protected readonly sceneId = computed(() => this.editor.snapshot()?.active_scene_id);
    private readonly regions = computed(() => this.editor.snapshot()?.project?.world_regions ?? []);
    protected readonly streamedCell = computed(() => this.regions().find(region => region.scene === this.sceneId()));
    protected readonly region = computed<WorldRegion | undefined>(() => this.regions()
        .find(region => region.scene === this.targetCell() && region.world === this.sceneId()));
    protected readonly cellFit = computed(() => {
        const bounds = this.region()?.bounds;
        if (!bounds) return null;
        const x = fitTerrainAxis(bounds.min[0], bounds.max[0]);
        const z = fitTerrainAxis(bounds.min[2], bounds.max[2]);
        return x && z ? {columns: x.samples, rows: z.samples, cell_size: [x.spacing, z.spacing] as const} : null;
    });
    private readonly tileAtCellOrigin = computed(() => {
        const min = this.region()?.bounds.min;
        return min && this.editor.document()?.entities.find(entity => entity.terrain_tile &&
            entity.transform.position[0] === min[0] && entity.transform.position[2] === min[2]);
    });
    protected readonly canFitCell = computed(() => !!this.cellFit() && !this.tileAtCellOrigin());
    protected readonly tiles = computed(() => this.editor.document()?.entities.filter(entity =>
        entity.active !== false && entity.terrain_tile?.enabled) ?? []);
    private readonly selectedTile = computed(() => {
        const selection = this.editor.selection();
        return this.tiles().find(tile => selection.includes(tile.key))?.key;
    });
    private readonly tileChoice = linkedSignal({
        source: () => ({scope: this.targetScope(), selected: this.selectedTile()}),
        computation: ({scope, selected}, previous) => {
            if (this.region() && previous?.source.scope !== scope) return this.tileAtCellOrigin()?.key ?? '';
            return selected ?? (previous?.source.scope === scope ? previous.value : '');
        },
    });
    protected readonly tile = computed(() => this.tiles().find(tile => tile.key === this.tileChoice()) ??
        (this.region() ? this.tiles().find(tile => tile.key === this.tileAtCellOrigin()?.key) : this.tiles()[0]));
    private readonly tileAsset = computed(() => this.tile()?.terrain_tile?.settings.asset_id);
    // A newly created flat tile has known bounds. Never reuse its dimensions after
    // changing tiles, editing the height field, or switching projects or scenes.
    private readonly flatTileOffset = linkedSignal({
        source: () => [this.targetScope(), this.tile()?.key, this.tileAsset()].join(':'),
        computation: (): [number, number] | null => null,
    });
    protected readonly tileStart = computed<Point | null>(() => {
        const offset = this.flatTileOffset();
        const origin = this.tile()?.transform.position;
        return offset && origin ? [origin[0] + offset[0], origin[1], origin[2] + offset[1]] : null;
    });
    protected readonly paintLayers = computed(() => {
        const id = this.tileAsset();
        if (!id) return [];
        const layers = this.editor.catalogueFiles().find(asset =>
            asset.kind === 'terrain_tile' && asset.asset_id === id)?.terrain_layers ?? [];
        return this.textures().filter(texture => texture.asset_id && layers.includes(texture.asset_id));
    });
    protected readonly tint = computed(() => {
        const [red, green, blue] = this.tile()?.material?.base_color_factor ?? [1, 1, 1];
        return linearColorToHex(red, green, blue);
    });
    protected readonly dirty = computed(() => this.editor.snapshot()?.dirty === true);
    protected readonly createSettings = linkedSignal({
        source: this.targetScope,
        computation: () => {
            const bounds = this.region()?.bounds;
            return {
                mode: (this.canFitCell() ? 'cell' : 'flat') as TileLayout, edge: 'east' as TerrainTileEdge,
                x: String(bounds?.min[0] ?? 0), y: String(bounds ? Math.max(bounds.min[1], Math.min(0, bounds.max[1])) : 0),
                z: String(bounds?.min[2] ?? 0), columns: '17', rows: '17', spacing: '1', slope: '45',
                layer1: '', layer2: '', layer3: '', layer4: '',
            };
        },
    });
    protected readonly createFields = form(this.createSettings);
    protected readonly brushSettings = linkedSignal({
        source: this.targetScope,
        computation: () => ({kind: 'raise' as TerrainBrushOperation['kind'],
            radius: String(Math.max(2, 2 * Math.max(...(this.cellFit()?.cell_size ?? [1])))),
            strength: '0.5', height: '0', layer: ''}),
    });
    protected readonly brushFields = form(this.brushSettings);

    private readonly createDraft = computed<TerrainTileDraft | null>(() => {
        const draft = this.createSettings();
        const slope = numberInRange(draft.slope, 0, 89);
        if (slope === null) return null;
        const tile = this.tile();
        if (draft.mode === 'neighbor') {
            return tile ? {max_walkable_slope_degrees: slope, neighbor: {entity_key: tile.key, edge: draft.edge}} : null;
        }
        const y = numberInRange(draft.y, -100_000, 100_000);
        const textures = this.textures();
        const layers = layerFields.map(field => draft[field]).filter(layer => layer.length > 0);
        if (y === null || new Set(layers).size !== layers.length ||
            !layers.every(layer => textures.some(asset => asset.asset_id === layer))) return null;
        if (draft.mode === 'cell') {
            const bounds = this.region()?.bounds;
            const fit = this.cellFit();
            return bounds && fit && this.canFitCell() ? {origin: [bounds.min[0], y, bounds.min[2]], ...fit,
                layers, max_walkable_slope_degrees: slope} : null;
        }
        const x = numberInRange(draft.x, -100_000, 100_000), z = numberInRange(draft.z, -100_000, 100_000);
        const columns = numberInRange(draft.columns, 2, 129), rows = numberInRange(draft.rows, 2, 129);
        const spacing = numberInRange(draft.spacing, 0.125, 16);
        if (x === null || z === null || columns === null || rows === null || spacing === null ||
            !Number.isInteger(columns) || !Number.isInteger(rows)) return null;
        return {origin: [x, y, z], columns, rows, cell_size: [spacing, spacing], layers,
            max_walkable_slope_degrees: slope};
    });
    private readonly brush = computed<TerrainBrush | null>(() => {
        const draft = this.brushSettings();
        const radius = numberInRange(draft.radius, 0.125, 128), strength = numberInRange(draft.strength, 0.01, 1);
        if (radius === null || strength === null) return null;
        if (draft.kind === 'flatten') {
            const height = numberInRange(draft.height, -10000, 10000);
            return height === null ? null : {radius, strength, operation: {kind: 'flatten', height}};
        }
        if (draft.kind === 'paint') {
            return this.paintLayers().some(asset => asset.asset_id === draft.layer)
                ? {radius, strength, operation: {kind: 'paint', asset_id: draft.layer}} : null;
        }
        return {radius, strength, operation: {kind: draft.kind}};
    });
    protected readonly stroke = computed(() => {
        const snapshot = this.editor.snapshot();
        const viewport = this.viewport.state();
        const stroke = viewport?.terrain_brush;
        return snapshot?.mode === 'edit' && stroke && viewport.workspace_generation !== null &&
            snapshot.active_scene_id === stroke.scene_id && snapshot.revision === stroke.revision ? stroke : null;
    });
    private readonly editAvailable = computed(() => this.supported() && !this.streamedCell() && !this.blocked() && !this.pending() &&
        this.editor.snapshot()?.mode === 'edit' && this.viewport.settings().view === 'scene');
    protected readonly canConfigure = computed(() => this.editAvailable() && !this.viewport.authoringGesture() &&
        !this.viewport.pending() && this.editing.ready());
    protected readonly canCreate = computed(() => this.canConfigure() && !!this.createDraft());
    protected readonly invalidTile = computed(() => this.canConfigure() && !this.createDraft());
    protected readonly canBegin = computed(() => this.canConfigure() && !!this.tile() && !!this.brush());
    protected readonly invalidBrush = computed(() => this.canConfigure() && !this.brush());
    protected readonly canCommit = computed(() => this.editAvailable() && this.stroke()?.phase === 'ready' && !this.viewport.pending());

    constructor() {
        effect(() => {
            if (!this.open() || this.streamedCell()) return;
            const scope = this.scope();
            // New tile revisions carry their own catalog identity.
            this.tileAsset();
            untracked(() => void this.loadTextures(scope));
        });
    }

    show(): void {
        if (!this.supported() || this.blocked() || this.pending() || this.stroke()) return;
        this.open.set(true);
        this.trigger()?.nativeElement.focus();
    }

    close(): void {
        if (!this.pending() && !this.stroke()) this.open.set(false);
    }

    protected toggle(): void {
        if (!this.pending() && !this.stroke()) this.open.update(open => !open);
    }

    private async loadTextures(scope: string): Promise<void> {
        try {
            await this.editor.assets();
        } catch (error: unknown) {
            if (this.current(scope) && this.open()) this.report(error);
        }
    }

    protected selectTile(key: string): void {
        if (this.canConfigure() && this.tiles().some(tile => tile.key === key)) this.tileChoice.set(key);
    }

    protected async create(): Promise<void> {
        const draft = this.createDraft();
        if (!draft || !this.canCreate()) return;
        const fittingCell = this.createSettings().mode === 'cell';
        await this.startEdit('create', async (sceneId, generation) => {
            const scope = await this.editor.authoringScope(generation);
            if (!this.current(`${generation}:${sceneId}`)) return;
            const snapshot = await this.editor.createTerrainTile({...draft, scene_id: sceneId,
                expected_generation: scope.nativeGeneration, expected_revision: scope.revision}, generation);
            if (!this.current(`${generation}:${sceneId}`)) return;
            this.tileChoice.set(snapshot.selection[0] ?? '');
            this.flatTileOffset.set(!draft.neighbor && this.tile()?.key === snapshot.selection[0] ? [
                halfSpan(draft.columns, draft.cell_size[0]),
                halfSpan(draft.rows, draft.cell_size[1]),
            ] : null);
            if (fittingCell) this.createSettings.update(settings => ({...settings, mode: 'flat'}));
        });
    }

    protected async setTint(picker: HTMLInputElement): Promise<void> {
        const tile = this.tile();
        const hex = picker.value;
        picker.value = this.tint();
        const color = linearColorFromHex(hex);
        if (!tile || !color || hex === this.tint() || !this.canConfigure()) return;
        await this.startEdit('tint', async (sceneId, generation) => {
            const snapshot = this.editor.snapshot();
            if (!snapshot || !this.current(`${generation}:${sceneId}`)) return;
            await this.editor.execute(CommandBuilder.material(tile.key, {base_color_factor: [...color, 1]}),
                generation, snapshot.revision);
        });
    }

    protected async begin(): Promise<void> {
        const brush = this.brush(), tile = this.tile();
        if (!brush || !tile || !this.canBegin()) return;
        await this.startEdit('begin', async (sceneId, generation) => {
            const scope = await this.editor.authoringScope(generation);
            if (!this.current(`${generation}:${sceneId}`)) return;
            await this.viewport.action({type: 'begin_terrain_stroke', scene_id: sceneId, terrain_key: tile.key, brush,
                expected_generation: scope.nativeGeneration, expected_revision: scope.revision});
        });
    }

    protected async commit(): Promise<void> {
        const stroke = this.stroke(), generation = this.viewport.state()?.workspace_generation;
        if (!stroke || generation == null || !this.canCommit()) return;
        const workspaceGeneration = this.editor.workspaceGeneration();
        await this.run('commit', () => this.editor.commitTerrainStroke({draft_id: stroke.draft_id,
            scene_id: stroke.scene_id, expected_generation: generation, expected_revision: stroke.revision}, workspaceGeneration));
    }

    protected async cancel(): Promise<boolean> {
        const stroke = this.stroke(), generation = this.viewport.state()?.workspace_generation;
        if (!stroke || generation == null || this.pending()) return false;
        return this.run('cancel', () => this.viewport.action({type: 'cancel_terrain_stroke',
            expected_generation: generation, draft_id: stroke.draft_id}));
    }

    private async startEdit(kind: 'create' | 'tint' | 'begin', edit: (sceneId: string, generation: number) => Promise<void>): Promise<void> {
        const generation = this.editor.workspaceGeneration();
        const sceneId = this.editor.snapshot()?.active_scene_id;
        if (!sceneId) return;
        await this.run(kind, async () => {
            const committed = await this.editing.withCommittedEdit(() => edit(sceneId, generation));
            if (!committed) throw new Error(this.editing.error() ?? 'Finish the current scene edit and try again.');
        });
    }

    private async run(kind: 'create' | 'tint' | 'begin' | 'commit' | 'cancel', operation: () => Promise<unknown>): Promise<boolean> {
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
