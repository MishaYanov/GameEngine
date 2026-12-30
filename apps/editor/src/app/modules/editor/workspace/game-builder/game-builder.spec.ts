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
    const expeditionAvailable = signal(false);
    const gameplayAvailable = signal(false);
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
        expeditionAvailable.set(false);
        gameplayAvailable.set(false);
        status = {player: false, camera: false, input: false, spawn: false, map: false, lighting: true, npc: false, objective: false,
            supplies:false, animation:false, player_key: null, allow_proposals: false, pending: null, current: defaultDraft()};
        await TestBed.configureTestingModule({
            imports: [GameBuilder],
            providers: [{provide: EditorService, useValue: {
                nativeAvailable: true, playing: () => false, workspaceGeneration: generation, assetCatalogVersion: assets,
                capabilities: () => expeditionAvailable() ? {gameplay_modules: [{id: 'expedition', default_roles: []}]} : null,
                snapshot: () => ({active_scene_id: 'main', revision: revision(), transaction: null, mode: 'edit',
                    project: {startup_scene_id: 'main', fixed_hz: 60, scenes: [{id: 'main', asset_path: 'scenes/main.json'}],
                        gameplay_module: gameplayAvailable() ? 'project' : null},
                    document: {entities: [], bindings: {}}}),
                document: () => ({entities: []}), selection, gameBuilder: call, assets: async () => [],
                modelAssets: () => [{name: 'Fir', path: 'trees/fir.glb', asset_id: 'fir'}], catalogueFiles: () => [],
            }}],
        }).compileComponents();
        fixture = TestBed.createComponent(GameBuilder);
        root = fixture.nativeElement;
        fixture.componentRef.setInput('active', true);
        await vi.waitFor(() => expect(root.textContent).toContain('1 / 6 ready'));
    });

    it('keeps project script edits across tabs and protects them when leaving', async () => {
        expect(button('Gameplay')).toBeUndefined();
        gameplayAvailable.set(true);
        await fixture.whenStable();
        await click('Gameplay');
        const runtime = root.querySelector<HTMLTextAreaElement>('editor-project-gameplay-settings textarea')!;
        runtime.value = 'runner.speed';
        runtime.dispatchEvent(new Event('input', {bubbles: true}));
        await click('Setup');
        expect(fixture.componentInstance.canLeaveProject()).toBe(false);
        await fixture.whenStable();
        expect(button('Gameplay').getAttribute('aria-pressed')).toBe('true');
        expect(runtime.value).toBe('runner.speed');
        await click('Reset to project');
        expect(fixture.componentInstance.canLeaveProject()).toBe(true);
    });

    it('opens the Expedition tab only when advertised and keeps edits across tabs', async () => {
        expect(button('Expedition')).toBeUndefined();
        expeditionAvailable.set(true);
        await fixture.whenStable();
        await click('Expedition');
        expect(button('Enable expedition')).toBeTruthy();
        const name = root.querySelector<HTMLInputElement>('editor-expedition-settings input:not([inputmode]):not([type=checkbox])')!;
        name.value = 'Lena';
        name.dispatchEvent(new Event('input', {bubbles: true}));
        await click('Setup');
        expect(fixture.componentInstance.canLeaveProject()).toBe(false);
        await fixture.whenStable();
        expect(button('Expedition').getAttribute('aria-pressed')).toBe('true');
        expect(root.querySelector<HTMLInputElement>('editor-expedition-settings input:not([inputmode]):not([type=checkbox])')!.value)
            .toBe('Lena');
        await click('Reset to project');
        expect(fixture.componentInstance.canLeaveProject()).toBe(true);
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

    it('reviews a first spawn with a player and floor, then uses existing ground without a second map', async () => {
        const setup = async () => {
            root.querySelector<HTMLButtonElement>('[aria-label="Review Spawning"]')!.click();
            await fixture.whenStable();
        };
        await setup();
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({steps: ['player', 'spawn', 'map']})});
        expect(call).not.toHaveBeenCalledWith('apply', expect.anything());
        await click('Cancel');
        await click('Modules');
        await click('Spawning');
        const input = root.querySelector<HTMLInputElement>('editor-builder-step .axes input')!;
        input.value = '3.5';
        input.dispatchEvent(new Event('change'));
        await fixture.whenStable();

        fixture.componentRef.setInput('active', false);
        fixture.detectChanges();
        status = {...status, map: true};
        revision.set(2);
        fixture.componentRef.setInput('active', true);
        await vi.waitFor(() => expect(root.querySelector<HTMLInputElement>('[aria-label="Include Map"]')!.checked).toBe(false));
        await click('Review changes (2)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({
            steps: ['player', 'spawn'], spawn: [3.5, 0, 0],
        })});
        status = {...status, player: true};
        await click('Validate');
        await setup();
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({steps: ['spawn']})});
    });

    it('includes spawn dependencies once and respects later manual choices', async () => {
        await click('None');
        const include = (label: string) => root.querySelector<HTMLInputElement>(`[aria-label="Include ${label}"]`)!;
        include('Spawning').click();
        await fixture.whenStable();
        expect(include('Player').checked).toBe(true);
        expect(include('Map').checked).toBe(true);
        include('Map').click();
        await fixture.whenStable();
        expect(include('Map').checked).toBe(false);
        expect(include('Spawning').checked).toBe(true);
    });

    it('drops an in-flight preview after the drawer is hidden', async () => {
        let finish!: (value: unknown) => void;
        call.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
        button('Build Essentials').click();
        fixture.componentRef.setInput('active', false);
        fixture.detectChanges();
        finish({changes: [], warnings: [], created: 0, updated: 0, removed: 0, preview_hash: 'old', status});
        await fixture.whenStable();
        fixture.componentRef.setInput('active', true);
        await fixture.whenStable();
        expect(button('Apply Changes')).toBeUndefined();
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

    it('loads the requested preset and keeps terrain while adding its nearby pickup', async () => {
        status = {...status, profiles:[{...defaultDraft(),profile:'survival',walk_speed:3.5,preset:'platform',supply_position:[0,0,-2],
            steps:['player','input','map','camera','spawn','supplies','lighting']}]};
        await click('Refresh');
        fixture.componentRef.setInput('initialProfile','survival');
        await fixture.whenStable();
        expect(root.querySelector<HTMLSelectElement>('[aria-label="Game profile"]')?.value).toBe('survival');
        await click('Review setup');
        expect(call).toHaveBeenCalledWith('preview',{draft:expect.objectContaining({walk_speed:3.5,profile:'survival'})});
        fixture.componentRef.setInput('initialProfile',null);
        fixture.componentRef.setInput('worldSpawn',[-8,0,0]);
        await fixture.whenStable();
        await click('Review changes (5)');
        expect(call).toHaveBeenCalledWith('preview',{draft:expect.objectContaining({
            spawn:[-8,0,0], supply_position:[-8,0,-2], steps:['player','camera','input','spawn','supplies'],
        })});
    });

    it('keeps the chosen companion relative to the world start and does not rebuild the map', async () => {
        status = {...status, profiles: [{...defaultDraft(), profile: 'top_down', npc_companion: true,
            steps: ['player', 'input', 'map', 'camera', 'spawn', 'npc', 'lighting']}]};
        await click('Refresh');
        fixture.componentRef.setInput('initialProfile', 'top_down');
        await fixture.whenStable();
        fixture.componentRef.setInput('initialProfile', null);
        fixture.componentRef.setInput('worldSpawn', [18, 0, 9]);
        await fixture.whenStable();
        await click('Review changes (5)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({
            steps: ['player', 'camera', 'input', 'spawn', 'npc'], spawn: [18, 0, 9],
            npc_start: [16, 0, 7], npc_destination: [20, 0, 7], npc_companion: true,
        })});
    });

    it('opens manual animation settings from the planner without previewing an incomplete draft', async () => {
        await click('Blueprints');
        const consume = vi.fn();
        fixture.componentInstance.planConsumed.subscribe(consume);
        fixture.componentRef.setInput('plannedDraft', 'animation');
        await fixture.whenStable();
        expect(root.querySelector('editor-builder-step')?.textContent).toContain('Choose a character');
        expect(root.querySelector<HTMLInputElement>('[aria-label="Include Movement animation"]')?.checked).toBe(true);
        expect(consume).toHaveBeenCalledOnce();
        expect(call).not.toHaveBeenCalledWith('preview', expect.anything());
        expect(call).not.toHaveBeenCalledWith('apply', expect.anything());
    });

    it('opens a local plan in review and waits for approval', async () => {
        const plan = {...defaultDraft(), profile:'adventure', steps:['player','map','spawn','camera']};
        const consume = vi.fn();
        fixture.componentInstance.planConsumed.subscribe(consume);
        fixture.componentRef.setInput('plannedDraft', plan);
        await fixture.whenStable();
        expect(call).toHaveBeenCalledWith('preview',{draft:plan});
        expect(consume).toHaveBeenCalledOnce();
        expect(call).not.toHaveBeenCalledWith('apply',expect.anything());
        await click('Apply Changes');
        expect(call).toHaveBeenCalledWith('apply',{draft:plan,preview_hash:'approved'});
    });

    it('finds a supply module and includes missing scene dependencies', async () => {
        await click('Modules');
        const query = root.querySelector<HTMLInputElement>('input[type=search]')!;
        query.value='supply';
        query.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(button('NPC follower')).toBeUndefined();
        await click('Supply pickup');
        await click('Review changes (4)');
        expect(call).toHaveBeenCalledWith('preview',{draft:expect.objectContaining({
            steps:['player','spawn','map','supplies'],
        })});
    });

    it('includes a missing player and spawn when switching to Follow player', async () => {
        await click('Modules');
        await click('NPC follower');
        const behavior = root.querySelector<HTMLSelectElement>('editor-builder-step select')!;
        behavior.value = 'follow';
        behavior.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        await click('Review changes (4)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({
            steps: ['player', 'spawn', 'map', 'npc'], npc_companion: true, npc_patrol: null,
        })});
    });

    it('reviews an optional NPC patrol with editable wait and proximity', async () => {
        await click('Modules');
        await click('NPC follower');
        const behavior = root.querySelector<HTMLSelectElement>('editor-builder-step select')!;
        behavior.value = 'patrol';
        behavior.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const distance = root.querySelector<HTMLInputElement>('editor-builder-step input[max="50"]')!;
        distance.value = '2';
        distance.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        await click('Review changes (4)');
        expect(call).toHaveBeenCalledWith('preview', {draft: expect.objectContaining({
            steps: ['player', 'spawn', 'map', 'npc'],
            npc_patrol: {wait_seconds: 1, pause_distance: 2},
        })});
    });

    it('exposes labelled setup controls without accessibility violations', async () => {
        const result = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(result.violations.map(issue => issue.id)).toEqual([]);
    });
});
