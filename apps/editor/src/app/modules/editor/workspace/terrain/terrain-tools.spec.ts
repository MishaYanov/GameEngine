import {computed, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import type {ComponentTypeDescriptor} from '../../../../core/editor/editor-components';
import type {TerrainBrushStatus} from '../../../../core/editor/terrain.models';
import type {WorldRegion} from '../../../../core/editor/scene-flow.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {TerrainTools} from './terrain-tools';

const terrainType: ComponentTypeDescriptor = {kind: 'terrain_tile', type_id: 'engine.terrain_tile', label: 'Terrain Tile',
    description: 'Terrain revision settings.', max_per_object: 1};
const textureId = '11111111-1111-4111-8111-111111111111';
const unrelatedTexture = '11111111-1111-4111-8111-111111111112';
const tile: SceneEntity = {
    key: 'hill', name: 'Hill', model_path: '', renderable: false,
    transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
    terrain_tile: {id: 'hill-surface', enabled: true, settings: {
        asset_id: '22222222-2222-4222-8222-222222222222', max_walkable_slope_degrees: 45,
    }},
};
const incomingStroke: TerrainBrushStatus = {
    draft_id: 'stroke-a', scene_id: 'main', revision: 9, phase: 'aiming', affected_tiles: 0, affected_samples: 0,
};

describe('native terrain authoring panel', () => {
    async function setup(supported = true) {
        const state = signal<{workspace_generation: number; terrain_brush?: TerrainBrushStatus}>({workspace_generation: 18});
        const create = vi.fn().mockResolvedValue({selection: ['hill']});
        const commit = vi.fn().mockResolvedValue({selection: ['hill']});
        const execute = vi.fn().mockResolvedValue({selection: ['hill']});
        const action = vi.fn().mockResolvedValue(undefined);
        const document = signal<{entities: SceneEntity[]}>({entities: [tile]});
        const editor = {
            nativeAvailable: true,
            workspaceGeneration: signal(2),
            snapshot: signal({active_scene_id: 'main', mode: 'edit', revision: 9, project: {world_regions: [] as WorldRegion[]}, document: document()}),
            capabilities: signal({component_types: supported ? [terrainType] : []}),
            catalogueFiles: signal([
                {kind: 'texture', asset_id: textureId, path: 'textures/grass.png'},
                {kind: 'texture', asset_id: unrelatedTexture, path: 'textures/stone.png'},
                {kind: 'terrain_tile', asset_id: tile.terrain_tile!.settings.asset_id, path: 'terrain/hill.terrain.json',
                    terrain_layers: [textureId]},
            ]),
            document,
            selection: signal(['hill']),
            assets: vi.fn().mockResolvedValue([]),
            authoringScope: vi.fn().mockResolvedValue({workspaceGeneration: 2, nativeGeneration: 18, revision: 9}),
            createTerrainTile: create, commitTerrainStroke: commit, execute,
        };
        TestBed.configureTestingModule({providers: [
            {provide: EditorService, useValue: editor},
            {provide: ViewportEditorService, useValue: {
                state, settings: signal({view: 'scene'}), pending: signal(0), action,
                authoringGesture: computed(() => !!state().terrain_brush),
            }},
            {provide: SceneEditingService, useValue: {
                ready: signal(true), error: signal(null),
                withCommittedEdit: async (op: () => Promise<void>) => { await op(); return true; },
            }},
        ]});
        const fixture = TestBed.createComponent(TerrainTools);
        const host: HTMLElement = fixture.nativeElement;
        const button = (name: string) => [...host.querySelectorAll('button')].find(item => item.textContent.trim() === name);
        const change = async (label: string, value: string) => {
            const field = [...host.querySelectorAll('label')].find(item => item.firstChild?.textContent?.trim() === label)
                ?.querySelector('select, input') as HTMLSelectElement | HTMLInputElement;
            field.value = value;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            field.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        await fixture.whenStable();
        return {fixture, host, button, change, create, commit, execute, action, state, editor};
    }

    it('uses the authoring scope for bounded flat and adjacent tiles', async () => {
        const panel = await setup();
        panel.button('Terrain')?.click();
        await panel.fixture.whenStable();
        await panel.change('Columns', '130');
        expect(panel.button('Create Terrain Tile')?.disabled).toBe(true);
        await panel.change('Columns', '17');
        await panel.change('Layer 1', textureId);
        panel.button('Create Terrain Tile')?.click();
        await vi.waitFor(() => expect(panel.create).toHaveBeenCalledExactlyOnceWith({
            scene_id: 'main', expected_generation: 18, expected_revision: 9, max_walkable_slope_degrees: 45,
            origin: [0, 0, 0], columns: 17, rows: 17, cell_size: [1, 1], layers: [textureId],
        }, 2));
        await panel.change('Layout', 'neighbor');
        expect(panel.host.textContent).not.toContain('Origin X');
        await panel.change('Edge', 'south');
        panel.button('Create Terrain Tile')?.click();
        await vi.waitFor(() => expect(panel.create).toHaveBeenNthCalledWith(2, {
            scene_id: 'main', expected_generation: 18, expected_revision: 9, max_walkable_slope_degrees: 45,
            neighbor: {entity_key: 'hill', edge: 'south'},
        }, 2));
    });

    it('offers the new flat tile center for player setup and drops it when the terrain changes', async () => {
        const panel = await setup();
        const request = vi.fn();
        panel.fixture.componentInstance.gameSetupRequested.subscribe(request);
        panel.fixture.componentInstance.show();
        await panel.fixture.whenStable();
        expect(panel.button('Set up player at tile center')).toBeUndefined();
        await panel.change('Columns', '9');
        await panel.change('Rows', '11');
        await panel.change('Spacing', '1.1');
        panel.editor.document.set({entities: [{...tile, transform: {...tile.transform, position: [7, 3, -20]}}]});
        panel.button('Create Terrain Tile')!.click();
        await vi.waitFor(() => expect(panel.button('Set up player at tile center')).toBeDefined());
        panel.button('Set up player at tile center')!.click();
        expect(request).toHaveBeenCalledWith([7 + 4 * 141 / 128, 3, -20 + 5 * 141 / 128]);
        panel.editor.document.set({entities: []});
        await panel.fixture.whenStable();
        expect(panel.button('Set up player at tile center')).toBeUndefined();
        panel.state.set({workspace_generation: 18, terrain_brush: incomingStroke});
        await panel.fixture.whenStable();
        expect(panel.button('Back to Game Builder')?.disabled).toBe(true);
        panel.state.set({workspace_generation: 18});
        await panel.fixture.whenStable();
        panel.button('Back to Game Builder')!.click();
        expect(request).toHaveBeenLastCalledWith(null);
    });

    it('fits terrain to the open cell away from world origin and scopes tint to its tile', async () => {
        const panel = await setup();
        panel.editor.document.set({entities: []});
        panel.editor.snapshot.update(snapshot => ({...snapshot, project: {world_regions: [
            {world: 'main', scene: 'east', bounds: {min: [500, -8, -500], max: [1000, 55, 0]},
                preload_distance: 110, release_distance: 185},
        ]}}));
        panel.fixture.componentRef.setInput('targetCell', 'east');
        await panel.fixture.whenStable();
        expect(panel.host.textContent).toContain('World terrain · main');
        expect(panel.host.textContent).toContain('Cell bounds · east');
        expect(panel.host.textContent).toContain('129 × 129 samples');
        panel.button('Create Terrain Tile')?.click();
        await vi.waitFor(() => expect(panel.create).toHaveBeenCalledExactlyOnceWith({
            scene_id: 'main', expected_generation: 18, expected_revision: 9, max_walkable_slope_degrees: 45,
            origin: [500, 0, -500], columns: 129, rows: 129, cell_size: [3.90625, 3.90625], layers: [],
        }, 2));

        const eastTile = {...tile, key: 'east-tile', transform: {...tile.transform, position: [500, 0, -500] as const},
            material: {base_color_factor: [1, 1, 1, 1] as const}};
        panel.editor.document.set({entities: [eastTile]});
        panel.editor.snapshot.update(snapshot => ({...snapshot, revision: 10, document: panel.editor.document()}));
        await panel.fixture.whenStable();
        await panel.change('Surface tint', '#ff0080');
        await vi.waitFor(() => expect(panel.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_material', key: 'east-tile',
            material: {base_color_factor: [1, 0, 0.2158605, 1]}}, 2, 10));
    });

    it('routes a streamed cell to its terrain owner instead of offering invalid creation commands', async () => {
        const panel = await setup();
        panel.editor.snapshot.update(snapshot => ({...snapshot, active_scene_id: 'east', project: {world_regions: [
            {world: 'main', scene: 'east', bounds: {min: [500, -8, -500], max: [1000, 55, 0]},
                preload_distance: 110, release_distance: 185},
        ]}}));
        const navigate = vi.fn();
        panel.fixture.componentInstance.worldTerrainRequested.subscribe(navigate);
        panel.button('Terrain')?.click();
        await panel.fixture.whenStable();
        expect(panel.button('Create Terrain Tile')).toBeUndefined();
        panel.button('Edit World Terrain')?.click();
        expect(navigate).toHaveBeenCalledExactlyOnceWith('east');
        expect(panel.create).not.toHaveBeenCalled();
    });

    it('commits only a current native preview and cancels by its native draft identity', async () => {
        const panel = await setup();
        panel.button('Terrain')?.click();
        await panel.fixture.whenStable();
        await panel.change('Operation', 'paint');
        expect(panel.button('Begin Stroke')?.disabled).toBe(true);
        const paint = [...panel.host.querySelectorAll('label')].find(item => item.textContent?.includes('Paint layer'))
            ?.querySelector('select');
        expect([...paint!.options].map(option => option.value)).toEqual(['', textureId]);
        await panel.change('Paint layer', textureId);
        panel.button('Begin Stroke')?.click();
        await vi.waitFor(() => expect(panel.action).toHaveBeenCalledExactlyOnceWith({
            type: 'begin_terrain_stroke', scene_id: 'main', expected_generation: 18, expected_revision: 9,
            terrain_key: 'hill', brush: {radius: 2, strength: 0.5, operation: {kind: 'paint', asset_id: textureId}},
        }));
        expect(panel.button('Commit Stroke')).toBeUndefined();
        panel.state.set({workspace_generation: 18, terrain_brush: incomingStroke});
        await panel.fixture.whenStable();
        expect(panel.button('Commit Stroke')?.disabled).toBe(true);
        const ready: TerrainBrushStatus = {...incomingStroke, phase: 'ready', affected_tiles: 2, affected_samples: 12};
        panel.state.set({workspace_generation: 18, terrain_brush: {...ready, phase: 'drawing'}});
        await panel.fixture.whenStable();
        expect(panel.button('Commit Stroke')?.disabled).toBe(true);
        expect(panel.host.querySelector('[role="status"]')?.textContent).toContain('Release to review');
        panel.state.set({workspace_generation: 18, terrain_brush: {...ready, revision: 8}});
        await panel.fixture.whenStable();
        expect(panel.button('Commit Stroke')).toBeUndefined();
        expect(panel.commit).not.toHaveBeenCalled();
        panel.state.set({workspace_generation: 18, terrain_brush: ready});
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('[role="status"]')?.textContent).toContain('12 sample edits across 2 tiles');
        panel.button('Commit Stroke')?.click();
        await vi.waitFor(() => expect(panel.commit).toHaveBeenCalledExactlyOnceWith({
            scene_id: 'main', expected_generation: 18, expected_revision: 9, draft_id: 'stroke-a',
        }, 2));
        await panel.fixture.whenStable();
        panel.button('Cancel Stroke')?.click();
        await vi.waitFor(() => expect(panel.action).toHaveBeenNthCalledWith(2, {
            type: 'cancel_terrain_stroke', expected_generation: 18, draft_id: 'stroke-a',
        }));
    });

    it('hides Terrain for an older native capability catalogue', async () => {
        const panel = await setup(false);
        expect(panel.button('Terrain')).toBeUndefined();
        expect(panel.editor.assets).not.toHaveBeenCalled();
    });
});
