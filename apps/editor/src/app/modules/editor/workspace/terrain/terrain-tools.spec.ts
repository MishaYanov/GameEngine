import {computed, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import type {ComponentTypeDescriptor} from '../../../../core/editor/editor-components';
import type {TerrainBrushStatus} from '../../../../core/editor/terrain.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {TerrainTools} from './terrain-tools';

const terrainType: ComponentTypeDescriptor = {kind: 'terrain_tile', type_id: 'engine.terrain_tile', label: 'Terrain Tile',
    description: 'Terrain revision settings.', max_per_object: 1};
const textureId = '11111111-1111-4111-8111-111111111111';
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
        const action = vi.fn().mockResolvedValue(undefined);
        const editor = {
            nativeAvailable: true,
            workspaceGeneration: signal(2),
            snapshot: signal({active_scene_id: 'main', mode: 'edit', revision: 9}),
            capabilities: signal({component_types: supported ? [terrainType] : []}),
            catalogueFiles: signal([{kind: 'texture', asset_id: textureId, path: 'textures/grass.png'}]),
            document: signal({entities: [tile]}),
            selection: signal(['hill']),
            assets: vi.fn().mockResolvedValue([]),
            authoringScope: vi.fn().mockResolvedValue({workspaceGeneration: 2, nativeGeneration: 18, revision: 9}),
            createTerrainTile: create, commitTerrainStroke: commit,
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
        return {fixture, host, button, change, create, commit, action, state, editor};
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

    it('commits only a current native preview and cancels by its native draft identity', async () => {
        const panel = await setup();
        panel.button('Terrain')?.click();
        await panel.fixture.whenStable();
        await panel.change('Operation', 'paint');
        expect(panel.button('Begin Stroke')?.disabled).toBe(true);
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
        panel.state.set({workspace_generation: 18, terrain_brush: {...ready, revision: 8}});
        await panel.fixture.whenStable();
        expect(panel.button('Commit Stroke')).toBeUndefined();
        expect(panel.commit).not.toHaveBeenCalled();
        panel.state.set({workspace_generation: 18, terrain_brush: ready});
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('[role="status"]')?.textContent).toContain('12 samples across 2 tiles');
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
