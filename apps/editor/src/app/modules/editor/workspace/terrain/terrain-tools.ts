import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {parseF32} from '../../../../core/editor/authoring-number';
import {EditorService} from '../../../../core/editor/editor.service';
import type {TerrainBrush, TerrainBrushOperation, TerrainTileDraft, TerrainTileEdge} from '../../../../core/editor/terrain.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';

const layerFields = ['layer1', 'layer2', 'layer3', 'layer4'] as const;

function numberInRange(draft: string, min: number, max: number): number | null {
    const value = parseF32(draft);
    return value !== null && value >= min && value <= max ? value : null;
}

@Component({
    selector: 'editor-terrain-tools',
    imports: [FormField, EditorIcon],
    host: {'[class.expanded-tool]': 'supported() && open()'},
    templateUrl: './terrain-tools.html',
    styleUrl: './terrain-tools.scss',
})
export class TerrainTools {
    readonly blocked = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly lifetime = inject(DestroyRef);

    protected readonly supported = computed(() => this.editor.nativeAvailable &&
        !!this.editor.capabilities()?.component_types?.some(type => type.kind === 'terrain_tile'));
    protected readonly open = signal(false);
    protected readonly pending = signal<'create' | 'begin' | 'commit' | 'cancel' | null>(null);
    private readonly scope = computed(() => `${this.editor.workspaceGeneration()}:${this.editor.snapshot()?.active_scene_id ?? ''}`);
    protected readonly error = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly layers = layerFields;
    protected readonly textures = computed(() => this.editor.catalogueFiles().filter(asset => asset.kind === 'texture' && asset.asset_id));
    protected readonly tiles = computed(() => this.editor.document()?.entities.filter(entity => entity.terrain_tile?.enabled) ?? []);
    private readonly tileChoice = linkedSignal({source: this.scope, computation: () => ''});
    protected readonly tile = computed(() => {
        const tiles = this.tiles();
        const key = this.tileChoice();
        const selection = this.editor.selection();
        return tiles.find(tile => tile.key === key) ?? tiles.find(tile => selection.includes(tile.key)) ?? tiles[0];
    });
    protected readonly createSettings = linkedSignal({
        source: this.scope,
        computation: () => ({
            mode: 'flat' as 'flat' | 'neighbor', edge: 'east' as TerrainTileEdge,
            x: '0', y: '0', z: '0', columns: '17', rows: '17', spacing: '1', slope: '45',
            layer1: '', layer2: '', layer3: '', layer4: '',
        }),
    });
    protected readonly createFields = form(this.createSettings);
    protected readonly brushSettings = linkedSignal({
        source: this.scope,
        computation: () => ({kind: 'raise' as TerrainBrushOperation['kind'], radius: '2', strength: '0.5', height: '0', layer: ''}),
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
        const x = parseF32(draft.x), y = parseF32(draft.y), z = parseF32(draft.z);
        const columns = numberInRange(draft.columns, 2, 129), rows = numberInRange(draft.rows, 2, 129);
        const spacing = numberInRange(draft.spacing, 0.125, 16);
        const textures = this.textures();
        const layers = layerFields.map(field => draft[field]).filter(layer => layer.length > 0);
        if (x === null || y === null || z === null || columns === null || rows === null || spacing === null ||
            !Number.isInteger(columns) || !Number.isInteger(rows) || new Set(layers).size !== layers.length ||
            !layers.every(layer => textures.some(asset => asset.asset_id === layer))) return null;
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
            return this.textures().some(asset => asset.asset_id === draft.layer)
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
    private readonly editAvailable = computed(() => this.supported() && !this.blocked() && !this.pending() &&
        this.editor.snapshot()?.mode === 'edit' && this.viewport.settings().view === 'scene');
    protected readonly canConfigure = computed(() => this.editAvailable() && !this.viewport.authoringGesture() &&
        !this.viewport.pending() && this.editing.ready());
    protected readonly canCreate = computed(() => this.canConfigure() && !!this.createDraft());
    protected readonly canBegin = computed(() => this.canConfigure() && !!this.tile() && !!this.brush());
    protected readonly canCommit = computed(() => this.editAvailable() && this.stroke()?.phase === 'ready' && !this.viewport.pending());

    protected async toggle(): Promise<void> {
        if (this.pending()) return;
        if (this.open()) {
            if (this.stroke() && !await this.cancel()) return;
            this.open.set(false);
        } else {
            this.open.set(true);
            const scope = this.scope();
            try {
                await this.editor.assets();
            } catch (error: unknown) {
                if (this.current(scope) && this.open()) this.report(error);
            }
        }
    }

    protected selectTile(key: string): void {
        if (this.canConfigure() && this.tiles().some(tile => tile.key === key)) this.tileChoice.set(key);
    }

    protected async create(): Promise<void> {
        const draft = this.createDraft();
        if (!draft || !this.canCreate()) return;
        await this.startEdit('create', async (sceneId, generation) => {
            const scope = await this.editor.authoringScope(generation);
            if (!this.current(`${generation}:${sceneId}`)) return;
            const snapshot = await this.editor.createTerrainTile({...draft, scene_id: sceneId,
                expected_generation: scope.nativeGeneration, expected_revision: scope.revision}, generation);
            if (this.current(`${generation}:${sceneId}`)) this.tileChoice.set(snapshot.selection[0] ?? '');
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

    private async startEdit(kind: 'create' | 'begin', edit: (sceneId: string, generation: number) => Promise<void>): Promise<void> {
        const generation = this.editor.workspaceGeneration();
        const sceneId = this.editor.snapshot()?.active_scene_id;
        if (!sceneId) return;
        await this.run(kind, async () => {
            const committed = await this.editing.withCommittedEdit(() => edit(sceneId, generation));
            if (!committed) throw new Error(this.editing.error() ?? 'Finish the current scene edit and try again.');
        });
    }

    private async run(kind: 'create' | 'begin' | 'commit' | 'cancel', operation: () => Promise<unknown>): Promise<boolean> {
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
