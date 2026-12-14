import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import {GameBuilder} from './game-builder';
import {defaultDraft, recipe, remapAsset, type Status, type CapturedObject} from './game-builder.models';
import {resizeGrid, stamp} from './sketch-grid';

const model: CapturedObject = {name: 'Pine', asset_id: 'tree', model_path: 'models/tree.glb', mesh_id: 'old', mesh_index: 0};
const missing = {path: model.model_path, id: model.asset_id, kind: 'model', missing: true};

describe('Game Builder recipes', () => {
    it('clamps sketches, preserves old cells on resize and moves a single spawn', () => {
        const grid = resizeGrid(['...'], 4, 3);
        const room = stamp(grid, {x: 2, z: 2}, {x: 1, z: 1}, 'f');
        expect(room).toEqual(['....', '.ff.', '.ff.']);
        const spawn = stamp(room, {x: 1, z: 1}, {x: 1, z: 1}, 's');
        expect(stamp(spawn, {x: 0, z: 0}, {x: 2, z: 2}, 's')).toEqual(['....', '.ff.', '.fs.']);
        expect(resizeGrid(room, 2, 2)).toEqual(['..', '.f']);
        expect(resizeGrid([], 128, 100).map(row => row.length)).toEqual(Array(64).fill(64));
    });

    it('removes inactive asset dependencies and rebinds the chosen mesh by slot', () => {
        const source = {...defaultDraft(), preset: 'selection' as const, input_asset: 'missing', objects: [model]};
        const changed = remapAsset(source, missing, {name: 'Fir', path: 'trees/fir.glb', asset_id: 'fir',
            meshes: [{id: 'new', index: 0, name: 'Fir'}]});
        expect(changed.objects[0]).toMatchObject({asset_id: 'fir', mesh_id: 'new', model_path: 'trees/fir.glb'});
        expect(source.objects[0].asset_id).toBe('tree');
        expect(recipe(changed, ['camera'])).toMatchObject({objects: [], preset: 'room', input_asset: null});
    });
});

describe('Game Builder panel', () => {
    let fixture: ComponentFixture<GameBuilder>;
    let root: HTMLElement;
    let status: Status;
    const revision = signal(1);
    const generation = signal(1);
    const assets = signal(1);
    const selection = signal(['tree-1']);
    const call = vi.fn(async (action: string, _data: unknown): Promise<unknown> => {
        switch (action) {
            case 'status': return status;
            case 'preview': return {changes: ['Set up camera'], warnings: [], created: 1, updated: 2, removed: 0,
                preview_hash: 'approved', status};
            case 'apply': return {};
            case 'capture': return [model];
            case 'blueprints': return [];
            case 'import_blueprint': return {id: '', name: 'Winter', description: '', tags: [], hash: '1',
                draft: {...defaultDraft(), preset: 'selection', objects: [model], replace_map: true}, dependencies: [missing]};
            default: return true;
        }
    });
    const button = (name: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
        .find(item => item.textContent?.trim() === name && !item.closest('[hidden]'))!;
    const click = async (name: string) => {
        button(name).click();
        await fixture.whenStable();
    };

    beforeEach(async () => {
        call.mockClear();
        revision.set(1);
        generation.set(1);
        assets.set(1);
        status = {player: false, camera: false, input: false, spawn: false, map: false, lighting: true, npc: false, objective: false,
            player_key: null, allow_proposals: false, pending: null, current: defaultDraft()};
        await TestBed.configureTestingModule({
            imports: [GameBuilder],
            providers: [{provide: EditorService, useValue: {
                nativeAvailable: true, playing: () => false, workspaceGeneration: generation, assetCatalogVersion: assets,
                snapshot: () => ({active_scene_id: 'main', revision: revision(), transaction: null, mode: 'edit'}),
                document: () => ({entities: []}), selection, gameBuilder: call, assets: async () => [],
                modelAssets: () => [{name: 'Fir', path: 'trees/fir.glb', asset_id: 'fir'}], catalogueFiles: () => [],
            }}],
        }).compileComponents();
        fixture = TestBed.createComponent(GameBuilder);
        root = fixture.nativeElement;
        fixture.componentRef.setInput('active', true);
        await vi.waitFor(() => expect(root.textContent).toContain('1 / 6 ready'));
    });

    it('reviews missing steps, applies one reviewed request and rejects stale reviews', async () => {
        await click('Build Essentials');
        const draft = {...defaultDraft(), steps: ['player', 'camera', 'input', 'spawn', 'map']};
        expect(call).toHaveBeenCalledWith('preview', {draft});
        expect(call).not.toHaveBeenCalledWith('apply', expect.anything());
        assets.set(2);
        await fixture.whenStable();
        expect(button('Apply Changes').disabled).toBe(true);
        await click('Build Essentials');
        revision.set(2);
        await fixture.whenStable();
        expect(button('Apply Changes').disabled).toBe(true);
        await click('Build Essentials');
        await click('Apply Changes');
        expect(call).toHaveBeenCalledWith('apply', {draft, preview_hash: 'approved'});
        expect(root.textContent).toContain('Save All');
    });

    it('captures just the layout and supports keyboard painting and undo', async () => {
        await click('Blueprints');
        await click('Capture selection');
        expect(root.textContent).toContain('Captured 1 objects');
        await click('Review changes (1)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({steps: ['map'], objects: [model]})});
        const preset = root.querySelector<HTMLSelectElement>('editor-builder-step select')!;
        preset.value = 'sketch';
        preset.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const cell = () => root.querySelector<HTMLButtonElement>('editor-sketch-grid .grid button')!;
        cell().dispatchEvent(new KeyboardEvent('keydown', {key: ' '}));
        await fixture.whenStable();
        expect(cell().dataset['cell']).toBe('f');
        await click('Undo');
        expect(cell().dataset['cell']).toBe('.');
        await click('Redo');
        expect(cell().dataset['cell']).toBe('f');
    });

    it('imports without silently replacing an existing map, then reconnects an asset', async () => {
        await click('Blueprints');
        await click('Import…');
        const pick = root.querySelector<HTMLSelectElement>('editor-blueprint-library select')!;
        pick.value = 'trees/fir.glb';
        pick.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        await click('Configure in Setup');
        await click('Review changes (6)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({replace_map: false,
            objects: [expect.objectContaining({asset_id: 'fir', model_path: 'trees/fir.glb'})]})});
    });

    it('sends the proposal id through explicit approval, then forgets reviews after a project switch', async () => {
        status = {...status, allow_proposals: true, pending: {id: 'pending', summary: 'Set up camera',
            draft: {...defaultDraft(), steps: ['camera']}, design: null}};
        await click('Refresh');
        await click('Review proposal');
        expect(call).toHaveBeenCalledWith('preview', expect.objectContaining({proposal_id: 'pending'}));
        await click('Apply Changes');
        expect(call).toHaveBeenCalledWith('apply', expect.objectContaining({proposal_id: 'pending', preview_hash: 'approved'}));
        await click('Review proposal');
        generation.set(2);
        await fixture.whenStable();
        expect(button('Apply Changes')).toBeUndefined();
    });

    it('keeps optional gameplay out of Essentials and exposes its values on review', async () => {
        await click('Build Essentials');
        expect(root.querySelector('.review')?.textContent).not.toContain('NPC follower');
        await click('Cancel');
        await click('Select all');
        await click('Review changes (8)');
        expect(root.querySelector('.review')?.textContent).toContain('Start (-2, 0, -2)');
        expect(root.querySelector('.review')?.textContent).toContain('Door (0, 0, -5)');
        expect(root.querySelector('.review')?.textContent).toContain('New local player');
    });

    it('exposes labelled setup controls without accessibility violations', async () => {
        const result = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(result.violations.map(issue => issue.id)).toEqual([]);
    });
});
