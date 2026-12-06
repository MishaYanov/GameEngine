import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import type {WaterRecipe, WatershedPreview} from '../../../../core/editor/water.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {WaterTools} from './water-tools';

const id = '11111111-1111-4111-8111-111111111111';
const draftId = '22222222-2222-4222-8222-222222222222';
const guard = {scene_id: 'main', expected_generation: 18, expected_revision: 9};
const body: WaterRecipe = {schema_version: 1, shape: {kind: 'body', boundary: [[0, 0], [4, 0], [4, 3]], elevation: 1},
    color_linear: [0.1, 0.3, 0.4], opacity: 0.8, surface_pattern: null};
const base: SceneEntity = {key: 'hill', name: 'Hill', model_path: '', renderable: false,
    transform: {position: [1, 2, 3], rotation: [0, 0, 0], scale: [1, 1, 1]}};
const hill: SceneEntity = {...base, terrain_tile: {id: 'surface', enabled: true,
    settings: {asset_id: id, max_walkable_slope_degrees: 45}}};
const pond: SceneEntity = {...base, key: 'pond', name: 'Pond', water_surface: {id: 'water', enabled: true, settings: {asset_id: id}}};

describe('water and watershed tools', () => {
    async function setup() {
        const snapshot = {active_scene_id: 'main', mode: 'edit', revision: 9, selection: [],
            document: {entities: [hill, pond]}};
        const editor = {
            nativeAvailable: true, workspaceGeneration: signal(2), snapshot: signal(snapshot),
            capabilities: signal({component_types: [{kind: 'water_surface'}]}),
            catalogueFiles: signal([{kind: 'texture', asset_id: id, path: 'textures/water.png'}]),
            document: signal(snapshot.document), selection: signal(['hill']),
            assets: vi.fn().mockResolvedValue([]),
            authoringScope: vi.fn().mockResolvedValue({workspaceGeneration: 2, nativeGeneration: 18, revision: 9}),
            loadWaterRecipe: vi.fn().mockResolvedValue(body),
            previewWaterSurface: vi.fn().mockResolvedValue({draft_id: draftId, vertices: 6, triangles: 4,
                bounds: {min: [0, 0, 0], max: [5, 0, 5]}}),
            previewWatershed: vi.fn(),
            commitWaterSurface: vi.fn().mockResolvedValue(snapshot),
            commitWatershed: vi.fn().mockResolvedValue(snapshot),
            cancelWaterPreview: vi.fn().mockResolvedValue(undefined),
            cancelWatershed: vi.fn().mockResolvedValue(undefined),
        };
        TestBed.configureTestingModule({providers: [
            {provide: EditorService, useValue: editor},
            {provide: ViewportEditorService, useValue: {authoringGesture: signal(false), pending: signal(0)}},
            {provide: SceneEditingService, useValue: {ready: signal(true), error: signal(null),
                withCommittedEdit: async (act: () => Promise<void>) => { await act(); return true; }}},
        ]});
        const fixture = TestBed.createComponent(WaterTools);
        const host: HTMLElement = fixture.nativeElement;
        const button = (name: string) => [...host.querySelectorAll('button')].find(item => item.textContent.trim() === name);
        const edit = async (label: string, value: string) => {
            const field = host.querySelector<HTMLInputElement>(`input[aria-label="${label}"]`) ??
                [...host.querySelectorAll('label')].find(item => item.firstChild?.textContent?.trim() === label)
                    ?.querySelector('select, input');
            if (!field) throw new Error(`Missing form control ${label}`);
            field.value = value;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            field.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        await fixture.whenStable();
        button('Water and Watershed')?.click();
        await fixture.whenStable();
        return {button, edit, editor, host, fixture};
    }

    it('previews a manually ordered river and requires the current native preview to publish', async () => {
        const panel = await setup();
        expect(panel.button('Commit Water Surface')).toBeUndefined();
        await panel.edit('Point 2 Width', '3.5');
        await panel.edit('Point 2 Speed', '2');
        await panel.edit('Surface pattern', id);
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Move point 2 up"]')?.click();
        await panel.fixture.whenStable();
        panel.button('Preview Water Surface')?.click();
        await vi.waitFor(() => expect(panel.editor.previewWaterSurface).toHaveBeenCalledWith({...guard,
            name: 'River', position: [0, 0, 0], recipe: {schema_version: 1, shape: {kind: 'river', points: [
                {position: [0, 0, 5], width: 3.5, speed: 2},
                {position: [0, 0, 0], width: 2, speed: 1},
                {position: [5, 0, 5], width: 2, speed: 1},
            ]}, color_linear: [0.04, 0.22, 0.33], opacity: 0.65, surface_pattern: id},
        }, 2));
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('[role="status"]')?.textContent).toContain('6 vertices and 4 triangles');
        panel.button('Commit Water Surface')?.click();
        await vi.waitFor(() => expect(panel.editor.commitWaterSurface).toHaveBeenCalledExactlyOnceWith({...guard, draft_id: draftId}, 2));
        await panel.fixture.whenStable();
        expect(panel.button('Commit Water Surface')).toBeUndefined();
    });

    it('loads a water body at its authored origin and discards a stale preview', async () => {
        const panel = await setup();
        await panel.edit('Water surface', 'pond');
        expect(panel.editor.loadWaterRecipe).toHaveBeenCalledWith('main', 'pond', {workspaceGeneration: 2, nativeGeneration: 18, revision: 9});
        expect(panel.host.textContent).not.toContain('Origin X');
        expect(panel.host.querySelector('[aria-label="Point 1 Y"]')).toBeNull();
        panel.button('Preview Water Surface')?.click();
        await vi.waitFor(() => expect(panel.editor.previewWaterSurface).toHaveBeenCalledWith({...guard,
            key: 'pond', name: 'Pond', position: [1, 2, 3], recipe: body,
        }, 2));
        await panel.fixture.whenStable();
        expect(panel.button('Commit Water Surface')).toBeTruthy();
        panel.editor.snapshot.update(old => ({...old, revision: old.revision + 1}));
        await panel.fixture.whenStable();
        expect(panel.button('Commit Water Surface')).toBeUndefined();
        expect(panel.editor.commitWaterSurface).not.toHaveBeenCalled();
    });

    it('cancels a running watershed by scope and releases any late result by draft token', async () => {
        const panel = await setup();
        let finish!: (preview: WatershedPreview) => void;
        panel.editor.previewWatershed.mockImplementation(() => new Promise(resolve => finish = resolve));
        await panel.edit('Workflow', 'watershed');
        panel.button('Add Outlet')?.click();
        await panel.fixture.whenStable();
        await panel.edit('Outlet 1 row', '4');
        panel.button('Preview Watershed')?.click();
        await vi.waitFor(() => expect(panel.editor.previewWatershed).toHaveBeenCalledWith({...guard,
            terrain_key: 'hill', erosion: null, outlets: [[0, 4]],
        }, 2));
        await panel.fixture.whenStable();
        panel.button('Cancel Calculation')?.click();
        expect(panel.editor.cancelWatershed).toHaveBeenNthCalledWith(1, guard, 2);
        finish({draft_id: draftId, columns: 5, rows: 5, changed_tiles: 0, sinks: 2, max_accumulation: 7, discharged: 1});
        await vi.waitFor(() => expect(panel.editor.cancelWatershed).toHaveBeenNthCalledWith(2, {...guard, draft_id: draftId}, 2));
        await panel.fixture.whenStable();
        expect(panel.button('Commit Watershed')).toBeUndefined();
    });
});
