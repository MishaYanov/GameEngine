import {computed, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {By} from '@angular/platform-browser';
import {invoke} from '@tauri-apps/api/core';
import {vi} from 'vitest';
import type {EditorSnapshot, ModelAsset, ProjectAssetFile} from '../../../../core/editor/editor.models';
import type {AudioClipDetails} from '../../../../core/editor/audio-clip.models';
import type {AnimatorAsset} from '../../../../core/editor/animator.models';
import type {ControlGraphAsset} from '../../../../core/editor/controls-graph.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {SceneSwitchService} from '../scene-actions/scene-switch.service';
import {SceneEditingService} from '../scene-editing.service';
import {ViewportAssetDragService} from '../viewport-asset-drag.service';
import {AnimatorAssets} from '../animator/animator-assets.service';
import {AnimatorWorkspaceService} from '../animator/animator-workspace.service';
import {ControlGraphWorkspaceService} from '../control-graph/control-graph-workspace.service';
import {AnimationWorkspaceService} from '../animation/animation-workspace.service';
import {type AssetsFolderNavigation, AssetsPanel} from './assets-panel';
import {PropAssetSelection} from '../prefabs/prop-asset-selection';
import {EditorContextMenuTrigger} from '../../../../shared/components/context-menu/context-menu-trigger';
import type {ContextMenuItem} from '../../../../shared/builder/context-menu-builder';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), isTauri: vi.fn(() => true)}));
vi.mock('@tauri-apps/api/event', () => ({listen: vi.fn()}));

const robot: ModelAsset = {name: 'Robot', path: 'props/robot.glb'};
const bell: ModelAsset = {name: 'Bell', path: 'bell.wav', kind: 'audio_clip', asset_id: 'bell-id'};
const bellDetails: AudioClipDetails = {
    sample_rate_hz: 16000, frames: 24000, channels: 1,
    references: [{asset_id: 'hardware', path: 'props/hardware.json'}],
};

function snapshot(): EditorSnapshot {
    return {
        active_scene_id: 'main', revision: 1, scene_revision: 1,
        project_dirty: false, dirty: false, can_undo: false, can_redo: false,
        mode: 'edit', paused: false, selection: [], transaction: null,
        scenes: [
            {id: 'main', asset_path: 'scenes/main.json', dirty: false, loaded: true},
            {id: 'courtyard', asset_path: 'scenes/courtyard.json', dirty: false, loaded: false},
        ],
        project: {
            schema_version: 1, name: 'Asset fixture', startup_scene_id: 'main',
            scenes: [{id: 'main', asset_path: 'scenes/main.json'}, {id: 'courtyard', asset_path: 'scenes/courtyard.json'}],
            fixed_hz: 60, max_catchup_steps: 8, behaviors: [], behavior_definitions: [],
        },
        document: {
            schema_version: 1, bindings: {}, entities: [], lights: [],
            camera: {position: [0, 0, 3], yaw: 0, pitch: 0, vertical_fov: 1, near: 0.1, far: 100},
        },
        snap: {enabled: false, translation: 1, rotation_radians: 0.1, scale: 0.1},
    };
}

type EditingStub = Pick<SceneEditingService, 'ready' | 'error' | 'withCommittedEdit'>;

interface PanelOptions {
    readonly models?: readonly ModelAsset[];
    readonly files?: readonly ProjectAssetFile[];
    readonly mode?: EditorSnapshot['mode'];
    readonly editing?: EditingStub;
    readonly nativeAvailable?: boolean;
    readonly animators?: readonly AnimatorAsset[];
    readonly controls?: readonly ControlGraphAsset[];
}

async function createPanel(options: PanelOptions = {}) {
    const current = signal<EditorSnapshot>({...snapshot(), mode: options.mode ?? 'edit'});
    const catalogueFiles = signal<readonly ProjectAssetFile[]>([
        ...(options.files ?? []),
        ...[...options.animators ?? [], ...options.controls ?? []].map(asset => ({
            asset_id: asset.id, kind: asset.kind, path: asset.path, name: asset.path.split('/').at(-1)!,
        })),
    ]);
    const modelAssets = signal<readonly ModelAsset[] | null>(options.models ?? null);
    const workspaceGeneration = signal(1);
    const busy = signal(false);
    const audioClipDetails = vi.fn(async (_id: string, _generation: number, _revision: number, _nativeGeneration: number | null) => bellDetails);
    const assets = vi.fn(async () => {
        modelAssets.set([robot]);
        return modelAssets()!;
    });
    const request = vi.fn(async (sceneId: string) => {
        current.update(value => ({...value, active_scene_id: sceneId}));
        return true;
    });
    const drag = {canBegin: () => true, candidate: vi.fn(), candidateScene: vi.fn()};
    const importModel = vi.fn(async (_path: string, _position: readonly [number, number, number], _generation?: number, _revision?: number) => {
        current.update(value => ({...value, dirty: true}));
        return current();
    });
    const loadPrefab = vi.fn(async (_path: string, _position: readonly [number, number, number], _generation?: number, _revision?: number) => current());
    const openAnimator = vi.fn(async () => true);
    const openControls = vi.fn(async () => true);
    const openAuthoredAsset = vi.fn(async (_id: string) => true);
    const openRustScriptInRustRover = vi.fn(async (_id: string, _generation: number) => {
    });
    TestBed.configureTestingModule({providers: [
        PropAssetSelection,
        {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => null, save: async () => undefined}},
        {provide: EditorService, useValue: {
            nativeAvailable: options.nativeAvailable ?? true,
            capabilities: () => ({}),
            snapshot: current, busy, playing: computed(() => current().mode === 'play'),
                modelAssets, catalogueFiles, assets, importModel, loadPrefab, workspaceGeneration, audioClipDetails,
                openRustScriptInRustRover,
        }},
            {provide: SceneSwitchService, useValue: {request, canSwitch: () => true}},
            {provide: ViewportAssetDragService, useValue: drag},
            {provide: AnimationWorkspaceService, useValue: {openAuthoredAsset, authoredOpenError: () => null}},
        ...(options.editing ? [{provide: SceneEditingService, useValue: options.editing}] : []),
        ...(options.animators ? [
            {provide: AnimatorAssets, useValue: {supported: () => true, assets: signal(options.animators)}},
            {provide: AnimatorWorkspaceService, useValue: {open: openAnimator}},
        ] : []),
        ...(options.controls ? [{provide: ControlGraphWorkspaceService, useValue: {
            supported: () => true, assets: signal(options.controls), open: openControls,
        }}] : []),
    ]});
    const fixture = TestBed.createComponent(AssetsPanel);
    const root = fixture.nativeElement as HTMLElement;
    const button = (label: string): HTMLButtonElement => {
        const candidate = [...root.querySelectorAll('button')].find(element => (element.getAttribute('aria-label') ?? element.textContent.trim()) === label);
        if (!candidate) throw new Error(`Missing asset button: ${label}`);
        return candidate;
    };
    const file = (path: string): HTMLButtonElement => {
        const candidate = root.querySelector<HTMLButtonElement>(`.asset-file[title="${path}"] button`);
        if (!candidate) throw new Error(`Missing asset file: ${path}`);
        return candidate;
    };
    const search = async (value: string): Promise<void> => {
        const input = root.querySelector<HTMLInputElement>('input[aria-label="Search Assets"]')!;
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    const filterBy = async (value: string): Promise<void> => {
        const filter = [...root.querySelectorAll<HTMLButtonElement>('button[data-asset-kind]')]
            .find(button => button.dataset['assetKind'] === value)!;
        filter.click();
        await fixture.whenStable();
        expect(filter.getAttribute('aria-pressed')).toBe('true');
    };
    const contextAction = (path: string, id: string): Extract<ContextMenuItem, { kind: 'action' }> => {
        const trigger = fixture.debugElement.queryAll(By.directive(EditorContextMenuTrigger))
            .find(candidate => candidate.nativeElement === file(path))!.injector.get(EditorContextMenuTrigger);
        const source = trigger.editorContextMenu();
        const items = typeof source === 'function' ? source() : source;
        const action = items.find(item => item.kind === 'action' && item.id === id);
        if (!action || action.kind !== 'action') throw new Error(`Missing asset context action: ${id}`);
        return action;
    };
    await fixture.whenStable();
    return {
        fixture,
        root,
        button,
        file,
        contextAction,
        current,
        modelAssets,
        catalogueFiles,
        workspaceGeneration,
        audioClipDetails,
        busy,
        assets,
        request,
        importModel,
        loadPrefab,
        openAnimator,
        openControls,
        openAuthoredAsset,
        openRustScriptInRustRover,
        search,
        filterBy,
        drag
    };
}

describe('AssetsPanel', () => {
    it('switches presentation, filters favorites and preserves the asset identity across folders', async () => {
        const panel = await createPanel({models: [robot, bell]});
        panel.button('Entire project').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Favorite asset').click();
        panel.button('Compact list').click();
        panel.button('Favorites').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('.asset-grid.tiles')).toBeNull();
        expect(panel.root.querySelectorAll('.asset-file')).toHaveLength(1);
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');
        panel.button('Show in Folder').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('props');
        panel.button('Thumbnail grid').click();
        await panel.fixture.whenStable();
        expect(panel.file(robot.path).querySelector('editor-asset-thumbnail')).toBeTruthy();
    });

    it('supports personal collections and recent selections without changing scene data', async () => {
        const panel = await createPanel({models: [robot, bell]});
        const original = panel.current();
        panel.button('Entire project').click();
        await panel.fixture.whenStable();
        panel.file(bell.path).click();
        await panel.fixture.whenStable();
        panel.root.querySelector<HTMLInputElement>('[aria-label="New collection name"]')!.value = 'Sounds';
        panel.button('Create and add').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        panel.button('Recent').click();
        await panel.fixture.whenStable();
        expect([...panel.root.querySelectorAll<HTMLElement>('.asset-file')].map(file => file.title)).toEqual([robot.path, bell.path]);
        panel.button('Sounds').click();
        await panel.fixture.whenStable();
        expect([...panel.root.querySelectorAll<HTMLElement>('.asset-file')].map(file => file.title)).toEqual([bell.path]);
        expect(panel.current()).toBe(original);
    });

    it('keeps the rendered catalog bounded while keeping all matches searchable', async () => {
        const models = Array.from({length: 150}, (_, index) => {
            const name = 'Prop ' + String(index).padStart(3, '0');
            return {name, path: name + '.glb'};
        });
        const panel = await createPanel({models});
        const results = () => panel.fixture.nativeElement.querySelectorAll('.asset-file');
        expect(results()).toHaveLength(63);
        panel.button('Next assets').click();
        await panel.fixture.whenStable();
        expect(results()).toHaveLength(64);
        await panel.search('Prop 149');
        expect(results()).toHaveLength(1);
        expect(panel.file('Prop 149.glb')).toBeTruthy();
    });

    it('shows authored references and sends the catalog identity when asking about an asset', async () => {
        const gate = {name: 'Gate', path: 'gate.glb', asset_id: 'gate-model'};
        const unused = {name: 'Spare', path: 'spare.glb', asset_id: 'spare-model'};
        const panel = await createPanel({models: [gate, unused]});
        const component = panel.fixture.componentInstance;
        const ask = vi.fn();
        component.askAssetRequested.subscribe(ask);
        const editor = TestBed.inject(EditorService);
        const mockSnapshot = editor.snapshot as unknown as ReturnType<typeof signal<EditorSnapshot>>;
        const entity = (key: string, model_path: string, asset_id: string) => ({
            key, name: key, renderable: true, model_path, asset_id,
            transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        } as const);
        mockSnapshot.update(current => ({...current, document: {...current.document, entities: [
            entity('Gate object', gate.path, gate.asset_id),
            entity('Broken object', 'missing.glb', 'missing-model'),
        ]}}));
        await panel.fixture.whenStable();
        panel.button('Used in Scene').click();
        await panel.fixture.whenStable();
        expect(panel.fixture.nativeElement.querySelectorAll('.asset-file')).toHaveLength(1);
        panel.file(gate.path).click();
        await panel.fixture.whenStable();
        panel.button('Ask Agent').click();
        expect(ask).toHaveBeenCalledWith({id: gate.asset_id, path: gate.path, label: gate.name});
        panel.button('Missing references (1)').click();
        await panel.fixture.whenStable();
        expect(panel.fixture.nativeElement.textContent).toContain('Broken object');
    });

    it('tracks terrain tiles and water recipes from component views and legacy attachments', async () => {
        const tile: ProjectAssetFile = {kind: 'terrain_tile', name: 'Bank', path: 'bank.json', asset_id: 'bank'};
        const water: ProjectAssetFile = {kind: 'water_recipe', name: 'Pond', path: 'pond.json', asset_id: 'pond'};
        const panel = await createPanel({models: [], files: [tile]});
        const terrain_tile = {id: 'tile', enabled: true, settings: {asset_id: 'bank', max_walkable_slope_degrees: 30}};
        const water_surface = {id: 'water', enabled: true, settings: {asset_id: 'pond'}};
        const base = {
            renderable: false, model_path: '', terrain_tile, water_surface,
            transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        } as const;
        panel.current.update(current => ({...current, document: {...current.document, entities: [
            {...base, key: 'old', name: 'Legacy'},
            {...base, key: 'new', name: 'Current', component_views: [
                {id: 'tile', schema_version: 1, enabled: true, data: {kind: 'terrain_tile', settings: terrain_tile.settings}},
                {id: 'water', schema_version: 1, enabled: true, data: {kind: 'water_surface', settings: water_surface.settings}},
            ]},
        ]}}));
        await panel.fixture.whenStable();
        panel.button('Used in Scene').click();
        panel.button('Missing references (2)').click();
        await panel.fixture.whenStable();
        expect(panel.file(tile.path)).toBeTruthy();
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Current · Water Recipe');
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Legacy · Water Recipe');

        panel.catalogueFiles.set([water]);
        await panel.fixture.whenStable();
        expect(panel.file(water.path)).toBeTruthy();
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Current · Terrain Tile');
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Legacy · Terrain Tile');
        panel.catalogueFiles.set([tile, water]);
        await panel.fixture.whenStable();
        expect(panel.root.querySelectorAll('.asset-file')).toHaveLength(2);
        expect(panel.root.querySelector('.asset-warnings')).toBeNull();
    });

    it('reuses scene references across selection and catalog changes and refreshes changed paths', async () => {
        const panel = await createPanel({models: [robot]});
        const readPath = vi.fn(() => robot.path);
        panel.current.update(current => ({...current, document: {...current.document, entities: [{
            key: 'robot', name: 'Robot', renderable: true, get model_path() { return readPath(); },
            transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        }]}}));
        panel.button('Used in Scene').click();
        await panel.fixture.whenStable();
        expect(panel.file(robot.path)).toBeTruthy();
        expect(readPath).toHaveBeenCalledTimes(1);
        const entries = panel.fixture.componentInstance.searchEntries;
        const original = entries();
        panel.current.update(current => ({
            ...current, selection: ['robot'], revision: 2, dirty: true,
            scenes: current.scenes.map(scene => ({...scene, dirty: true})),
        }));
        await panel.fixture.whenStable();
        expect(entries()).toBe(original);

        panel.current.update(current => ({...current, scenes: current.scenes.map(scene =>
            scene.id === 'main' ? {...scene, asset_path: 'renamed.json'} : scene)}));
        await panel.fixture.whenStable();
        expect(entries()).toContainEqual(expect.objectContaining({sceneId: 'main', path: 'renamed.json'}));
        panel.modelAssets.set([{...robot, path: 'props/replacement.glb'}]);
        await panel.fixture.whenStable();
        expect(panel.root.querySelectorAll('.asset-file')).toHaveLength(0);
        expect(panel.button('Missing references (1)')).toBeTruthy();
        expect(readPath).toHaveBeenCalledTimes(1);

        panel.current.update(current => ({...current, document: {...current.document, entities: []}}));
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('.asset-warnings')).toBeNull();
    });

    it('refreshes project screen references without a scene edit', async () => {
        const panel = await createPanel({models: []});
        panel.current.update(current => ({...current, project: {...current.project, game_hud: 'hud'}}));
        await panel.fixture.whenStable();
        panel.button('Missing references (1)').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Asset fixture · HUD');
        panel.current.update(current => ({...current, project: {...current.project, game_hud: null, game_pause_ui: 'menu'}}));
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('.asset-warnings')?.textContent).toContain('Asset fixture · Pause Menu');
    });

    it('opens only the clicked Rust script in RustRover and reports a missing IDE', async () => {
        const script: ProjectAssetFile = {
            kind: 'rust_script', asset_id: 'rust-source',
            path: 'scripts/follow rain.rs', name: 'follow rain.rs'
        };
        const panel = await createPanel({files: [script]});
        await panel.search('follow rain');
        const action = panel.contextAction(script.path, 'asset.open-in-rustrover');
        expect(action.label).toBe('Open in RustRover');
        await action.execute();
        await panel.fixture.whenStable();
        expect(panel.openRustScriptInRustRover).toHaveBeenCalledExactlyOnceWith('rust-source', 1);
        expect(panel.root.textContent).toContain('Script sent to RustRover.');

        panel.file(script.path).click();
        await panel.fixture.whenStable();
        panel.openRustScriptInRustRover.mockRejectedValueOnce(new Error('RustRover was not found.'));
        panel.button('Open in RustRover').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('RustRover was not found.');

        panel.workspaceGeneration.set(2);
        await action.execute();
        expect(panel.openRustScriptInRustRover).toHaveBeenCalledTimes(2);
    });

    it('searches the full catalog by display name or path and restores the current folder when cleared', async () => {
        const prop: ModelAsset = {name: 'Main Gate', path: 'blueprints/entrance.json', kind: 'prefab', asset_id: 'gate'};
        const panel = await createPanel({models: [robot, prop, bell]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        expect(panel.file(robot.path)).toBeTruthy();

        await panel.search('  MAIN gATE  ');
        expect(panel.file(prop.path).textContent).toContain(prop.path);
        expect(panel.root.querySelector('.asset-file[title="props/robot.glb"]')).toBeNull();
        await panel.search('props\\robot');
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-label="Selected asset"]')?.textContent).toContain('Robot');

        await panel.search('absent asset');
        expect(panel.root.querySelector('[role="status"]')?.textContent).toContain('No matching assets.');
        expect(panel.root.querySelector('[aria-label="Selected asset"]')).toBeNull();
        await panel.search('');
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('props');
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');
    });

    it('opens matched graph assets and combines search with the Audio Clips kind filter', async () => {
        const animator: AnimatorAsset = {
            id: 'animator', kind: 'animator_graph', path: 'animators/bell.animator.json',
            revision: 1, fingerprint: 'animator-fixture', bytes: 50,
        };
        const controls: ControlGraphAsset = {
            id: 'controls', kind: 'controls_graph', path: 'controls/bell.controls.json',
            revision: 1, fingerprint: 'controls-fixture', bytes: 50,
        };
        const panel = await createPanel({models: [robot, bell], animators: [animator], controls: [controls]});
        await panel.search('animators/bell');
        expect(panel.root.textContent).not.toContain('No matching assets.');
        panel.file(animator.path).click();
        await panel.fixture.whenStable();
        panel.button('Open Animator').click();
        expect(panel.openAnimator).toHaveBeenCalledExactlyOnceWith(animator.id);

        await panel.search('BELL');
        panel.file(controls.path).click();
        await panel.fixture.whenStable();
        panel.button('Open Controls Graph').click();
        expect(panel.openControls).toHaveBeenCalledExactlyOnceWith(controls.id);
        await panel.filterBy('audio_clip');
        expect(panel.file(bell.path)).toBeTruthy();
        expect(panel.root.querySelector<HTMLDetailsElement>('.more-filters')?.open).toBe(false);
        await panel.search('robot');
        expect(panel.root.querySelector('[role="status"]')?.textContent).toContain('No matching assets.');
    });

    it('shows additional asset types on request and names the active type in the compact row', async () => {
        const files: ProjectAssetFile[] = [
            {asset_id: 'clip', kind: 'animation_clip', name: 'Bell turn', path: 'bell.clip.json'},
            {asset_id: 'sky', kind: 'sky_panorama', name: 'Clouds', path: 'sky/clouds.png'},
        ];
        const panel = await createPanel({models: [robot, bell], files});
        panel.button('Entire project').click();
        await panel.fixture.whenStable();
        const details = panel.root.querySelector<HTMLDetailsElement>('.more-filters')!;
        const summary = details.querySelector('summary')!;
        expect(details.open).toBe(false);
        expect(summary.textContent.trim()).toBe('More types');
        details.open = true;
        await panel.filterBy('animation_clip');
        expect(details.open).toBe(false);
        expect(summary.textContent.trim()).toBe('Animation Clips');
        expect(panel.file('bell.clip.json')).toBeTruthy();
        expect(panel.root.querySelector('.asset-file[title="sky/clouds.png"]')).toBeNull();
        await panel.filterBy('all');
        expect(summary.textContent.trim()).toBe('More types');
    });

    it('limits search to the chosen file kind and preserves the browsing folder', async () => {
        const prop: ModelAsset = {name: 'Robot assembly', path: 'blueprints/robot.json', kind: 'prefab', asset_id: 'robot-prop'};
        const panel = await createPanel({models: [robot, prop, bell]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();

        await panel.filterBy('prefab');
        expect(panel.root.querySelector('[aria-label="Selected asset"]')).toBeNull();
        expect(panel.root.querySelector('[role="status"]')?.textContent).toContain('Choose Entire project or search across project folders.');
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('props');
        expect(panel.root.querySelector('button[data-asset-kind="animator_graph"]')).toBeNull();
        await panel.search('robot');
        expect(panel.file(prop.path)).toBeTruthy();
        expect(panel.root.querySelector('.asset-file[title="props/robot.glb"]')).toBeNull();

        await panel.filterBy('model');
        expect(panel.file(robot.path)).toBeTruthy();
        expect(panel.root.querySelector('.asset-file[title="blueprints/robot.json"]')).toBeNull();
        await panel.filterBy('scene');
        await panel.search('scenes/main');
        expect(panel.file('scenes/main.json').textContent).toContain('Active');
        await panel.filterBy('all');
        await panel.search('');
        expect(panel.file(robot.path)).toBeTruthy();
    });

    it('browses graphs in their actual folders and across the whole project', async () => {
        const animator: AnimatorAsset = {
            id: 'animator', kind: 'animator_graph', path: 'graphs/idle.animator.json',
            revision: 1, fingerprint: 'animator-fixture', bytes: 50,
        };
        const controls: ControlGraphAsset = {
            id: 'controls', kind: 'controls_graph', path: 'graphs/idle.controls.json',
            revision: 1, fingerprint: 'controls-fixture', bytes: 50,
        };
        const panel = await createPanel({models: [robot], animators: [animator], controls: [controls]});
        await panel.filterBy('animator_graph');
        panel.button('graphs').click();
        await panel.fixture.whenStable();
        expect(panel.file(animator.path)).toBeTruthy();
        expect(panel.root.querySelector('[data-asset-id="controls"]')).toBeNull();

        await panel.filterBy('controls_graph');
        panel.button('Entire project').click();
        await panel.fixture.whenStable();
        expect(panel.file(controls.path).textContent).toContain('graphs/idle.controls.json');
        expect(panel.root.querySelector('[data-asset-id="animator"]')).toBeNull();
        panel.file(controls.path).dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
        expect(panel.openControls).toHaveBeenCalledExactlyOnceWith(controls.id);
    });

    it('shows game audio and authored assets while Play keeps all authoring actions blocked', async () => {
        const clip: ProjectAssetFile = {
            kind: 'animation_clip',
            name: 'Turn',
            path: 'clips/turn.clip.json',
            asset_id: 'clip-turn'
        };
        const music: ProjectAssetFile = {kind: 'game_audio', name: 'Vault Theme', path: 'audio/the-vault.wav'};
        const sky: ProjectAssetFile = {
            kind: 'sky_panorama',
            name: 'Night Sky',
            path: 'environment/night.png',
            asset_id: 'sky-night'
        };
        const panel = await createPanel({mode: 'play', files: [clip, music, sky]});
        expect(panel.assets).toHaveBeenCalledOnce();
        panel.button('audio').click();
        await panel.fixture.whenStable();
        panel.file(music.path).click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-label="Selected asset"]')?.textContent).toContain('Used by game audio settings.');
        expect(panel.root.querySelector('[aria-label="Add to Scene"]')).toBeNull();
        panel.button('Current folder').click();
        await panel.search('night');
        expect(panel.root.querySelector('[data-asset-id="sky-night"]')).toBeNull();
        panel.button('Entire project').click();
        await panel.fixture.whenStable();
        expect(panel.file(sky.path)).toBeTruthy();

        await panel.search('turn');
        panel.file(clip.path).click();
        await panel.fixture.whenStable();
        expect(panel.button('Open Animation Clip').disabled).toBe(true);
        panel.file(clip.path).dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
        expect(panel.openAuthoredAsset).not.toHaveBeenCalled();
        expect(panel.importModel).not.toHaveBeenCalled();
    });

    it('opens the saved Animation Clip by stable identity', async () => {
        const clip: ProjectAssetFile = {
            kind: 'animation_clip',
            name: 'Turn',
            path: 'clips/turn.clip.json',
            asset_id: 'clip-turn'
        };
        const panel = await createPanel({models: [robot], files: [clip]});
        panel.button('clips').click();
        await panel.fixture.whenStable();
        panel.file(clip.path).dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
        expect(panel.openAuthoredAsset).toHaveBeenCalledExactlyOnceWith(clip.asset_id);
        expect(panel.importModel).not.toHaveBeenCalled();
    });

    it('shows the exact search result in its folder and keeps the kind filter', async () => {
        const matchingName: ModelAsset = {name: 'Robot', path: 'models/robot.glb', asset_id: 'duplicate-name'};
        const excludedProp: ModelAsset = {name: 'Robot prop', path: 'props/robot.prop.json', kind: 'prefab'};
        const panel = await createPanel({models: [robot, matchingName, excludedProp]});
        const visits: AssetsFolderNavigation[] = [];
        panel.fixture.componentInstance.folderNavigated.subscribe(visit => visits.push(visit));
        panel.button('models').click();
        await panel.fixture.whenStable();
        await panel.filterBy('model');
        await panel.search('robot');
        expect(panel.file(matchingName.path)).toBeTruthy();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Show in Folder').click();
        await panel.fixture.whenStable();

        expect(panel.root.querySelector<HTMLInputElement>('input[type="search"]')?.value).toBe('');
        expect(panel.root.querySelector<HTMLElement>('button[data-asset-kind][aria-pressed="true"]')?.dataset['assetKind']).toBe('model');
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('props');
        expect(panel.root.querySelector('.asset-file[title="props/robot.prop.json"]')).toBeNull();
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');
        expect(panel.root.ownerDocument.activeElement).toBe(panel.file(robot.path));
        expect(panel.importModel).not.toHaveBeenCalled();
        expect(panel.current().dirty).toBe(false);
        expect(visits).toEqual([{previous: '', current: 'models'}, {previous: 'models', current: 'props'}]);

        panel.fixture.componentInstance.browse('prefab');
        await panel.fixture.whenStable();
        expect(visits.at(-1)).toEqual({previous: 'props', current: ''});
        panel.fixture.componentInstance.browse('model');
        await panel.fixture.whenStable();
        expect(visits).toHaveLength(3);
        expect(panel.root.ownerDocument.activeElement).toBe(panel.root.querySelector('input[aria-label="Search Assets"]'));
    });

    it('reveals a scene result from its context menu and ignores a result removed by a new query', async () => {
        const path = 'scenes/courtyard.json';
        const panel = await createPanel({models: [robot]});
        await panel.search('courtyard');
        const action = panel.contextAction(path, 'asset.show-in-folder');
        await panel.search('robot');
        await action.execute();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector<HTMLInputElement>('input[type="search"]')?.value).toBe('robot');
        expect(panel.file(robot.path)).toBeTruthy();

        await panel.search('courtyard');
        await panel.contextAction(path, 'asset.show-in-folder').execute();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('scenes');
        expect(panel.root.ownerDocument.activeElement).toBe(panel.file(path));
        expect(panel.file(path).getAttribute('aria-pressed')).toBe('true');
        expect(panel.request).not.toHaveBeenCalled();
    });

    it('filters Audio Clips and shows native duration, format and reverse references with focus on the row', async () => {
        const panel = await createPanel({models: [robot, bell]});
        await panel.filterBy('audio_clip');
        expect(panel.button('props')).toBeDefined();
        expect(panel.root.querySelector('.asset-file[title="props/robot.glb"]')).toBeNull();

        const row = panel.file(bell.path);
        row.focus();
        row.click();
        await panel.fixture.whenStable();
        expect(panel.audioClipDetails).toHaveBeenCalledExactlyOnceWith('bell-id', 1, 1, null);
        expect(row.classList.contains('drag-source')).toBe(false);
        expect(document.activeElement).toBe(row);
        const details = panel.root.querySelector('[aria-label="Audio Clip details"]');
        expect(details?.textContent).toContain('1.5 s');
        expect(details?.textContent).toContain('16-bit mono PCM WAV');
        expect(details?.textContent).toContain('props/hardware.json');
        expect(panel.root.textContent).not.toContain('Add to Scene');
    });

    it('offers a retry when native Audio Clip metadata fails', async () => {
        const panel = await createPanel({models: [bell]});
        panel.audioClipDetails.mockRejectedValueOnce(new Error('The WAV no longer matches its asset fingerprint.'));
        panel.file(bell.path).click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('editor-audio-clip-details [role="alert"]')?.textContent).toContain('asset fingerprint');
        panel.button('Retry Audio Clip details').click();
        await panel.fixture.whenStable();
        expect(panel.audioClipDetails).toHaveBeenCalledTimes(2);
        expect(panel.root.querySelector('[aria-label="Audio Clip details"]')).not.toBeNull();
    });

    it('reveals a linked Prop by stable asset ID and focuses its current catalogue row', async () => {
        const source: ModelAsset = {
            kind: 'prefab', asset_id: 'gate-source', name: 'Gate', path: 'props/moved/gate.json',
        };
        const duplicate = {...source, asset_id: 'different-source', path: 'prefabs/gate.json'};
        const panel = await createPanel({models: [duplicate, source]});
        const visits: AssetsFolderNavigation[] = [];
        panel.fixture.componentInstance.folderNavigated.subscribe(visit => visits.push(visit));
        const reveal = TestBed.inject(PropAssetSelection);

        await panel.search('unrelated search');
        reveal.reveal({sourceId: source.asset_id!, workspaceGeneration: 1, sceneId: 'main'});
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('moved');
        expect(panel.root.querySelector<HTMLInputElement>('input[type="search"]')?.value).toBe('');
        const selected = panel.file(source.path);
        expect(selected.getAttribute('aria-pressed')).toBe('true');
        expect(panel.root.ownerDocument.activeElement).toBe(selected);
        expect(panel.assets).not.toHaveBeenCalled();
        expect(panel.current().dirty).toBe(false);

        reveal.reveal({sourceId: duplicate.asset_id, workspaceGeneration: 0, sceneId: 'main'});
        await panel.fixture.whenStable();
        expect(selected.getAttribute('aria-pressed')).toBe('true');
        expect(reveal.request()).toBeNull();
        expect(visits).toEqual([{previous: '', current: 'props/moved'}]);
    });

    it('reports a missing linked Prop without selecting an asset at its former path', async () => {
        const panel = await createPanel({models: [{...robot, path: 'prefabs/gate.json', kind: 'prefab'}]});
        TestBed.inject(PropAssetSelection).reveal({sourceId: 'removed', workspaceGeneration: 1, sceneId: 'main'});
        await panel.fixture.whenStable();
        expect(panel.assets).toHaveBeenCalledOnce();
        expect(panel.root.querySelector('[role=alert]')?.textContent).toContain('linked Prop source is unavailable');
        expect(panel.root.querySelector('.asset-details')).toBeNull();
        expect(panel.loadPrefab).not.toHaveBeenCalled();
    });

    it('adds the clicked asset through the field commit flow independently of the selected file', async () => {
        const crate: ModelAsset = {name: 'Crate', path: 'props/crate.glb'};
        const withCommittedEdit = vi.fn(async (action: () => Promise<void>) => {
            await action();
            return true;
        });
        const panel = await createPanel({
            models: [robot, crate], editing: {
                ready: signal(true), error: signal(null), withCommittedEdit,
            }
        });
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        await panel.contextAction(crate.path, 'asset.add-model').execute();
        await panel.fixture.whenStable();
        expect(panel.importModel).toHaveBeenCalledExactlyOnceWith(crate.path, [0, 0, 0], 1, 1);
        expect(withCommittedEdit).toHaveBeenCalledOnce();
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');
    });

    it('offers scene and prefab actions for their clicked files without selecting them first', async () => {
        const prefab: ModelAsset = {name: 'Actor', path: 'prefabs/actor.json', kind: 'prefab'};
        const panel = await createPanel({models: [robot, prefab]});
        panel.button('prefabs').click();
        await panel.fixture.whenStable();
        await panel.contextAction(prefab.path, 'asset.instantiate-prefab').execute();
        expect(panel.loadPrefab).toHaveBeenCalledExactlyOnceWith(prefab.path, [0, 0, 0], 1, 1);
        panel.button('Up').click();
        await panel.fixture.whenStable();
        panel.button('scenes').click();
        await panel.fixture.whenStable();
        expect(panel.contextAction('scenes/main.json', 'asset.open-scene').disabled).toBe(true);
        await panel.contextAction('scenes/courtyard.json', 'asset.open-scene').execute();
        expect(panel.request).toHaveBeenCalledExactlyOnceWith('courtyard');
    });

    it('blocks an open asset action after authoring becomes unavailable, scene changes, or workspace changes', async () => {
        const panel = await createPanel({models: [robot]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        const add = panel.contextAction(robot.path, 'asset.add-model');
        panel.current.update(value => ({...value, mode: 'play'}));
        await panel.fixture.whenStable();
        await add.execute();
        panel.current.update(value => ({...value, mode: 'edit', active_scene_id: 'courtyard'}));
        await panel.fixture.whenStable();
        await add.execute();
        panel.current.update(value => ({...value, active_scene_id: 'main'}));
        panel.workspaceGeneration.set(2);
        await panel.fixture.whenStable();
        await add.execute();
        expect(panel.importModel).not.toHaveBeenCalled();
    });

    it('resolves moved asset identities and rejects deleted assets before context actions execute', async () => {
        const original: ModelAsset = {...robot, asset_id: 'robot-id'};
        const panel = await createPanel({models: [original]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        const add = panel.contextAction(original.path, 'asset.add-model');
        panel.modelAssets.set([{...original, path: 'props/moved.glb'}]);
        await panel.fixture.whenStable();
        await add.execute();
        expect(panel.importModel).toHaveBeenCalledExactlyOnceWith('props/moved.glb', [0, 0, 0], 1, 1);
        panel.modelAssets.set([]);
        await panel.fixture.whenStable();
        await add.execute();
        expect(panel.importModel).toHaveBeenCalledOnce();
    });

    it('retains selection through real service publication and the following catalog refresh', async () => {
        const original: ModelAsset = {...robot, asset_id: 'robot-id', kind: 'model'};
        const moved: ModelAsset = {...original, path: 'props/moved.glb'};
        let resolve!: (assets: readonly ModelAsset[]) => void;
        const refreshed = new Promise<readonly ModelAsset[]>(done => resolve = done);
        vi.mocked(invoke).mockReset()
            .mockResolvedValueOnce(snapshot())
            .mockResolvedValueOnce([original])
            .mockResolvedValueOnce({operation_id: 'move', asset: moved, snapshot: {...snapshot(), revision: 2}})
            .mockReturnValueOnce(refreshed);
        TestBed.configureTestingModule({providers: [EditorService,
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => null, save: async () => undefined}},
            {provide: SceneSwitchService, useValue: {request: vi.fn(), canSwitch: () => true}},
        ]});
        const editor = TestBed.inject(EditorService);
        await editor.openProject('project.json');
        await editor.assets();
        const fixture = TestBed.createComponent(AssetsPanel);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        [...root.querySelectorAll('button')].find(button => button.textContent.trim() === 'props')!.click();
        await fixture.whenStable();
        const file = (path: string) => root.querySelector<HTMLButtonElement>(`.asset-file[title="${path}"] button`);
        file(original.path)!.click();
        await fixture.whenStable();
        await editor.moveAsset('robot-id', moved.path, {workspaceGeneration: editor.workspaceGeneration(), nativeGeneration: 17, revision: 1});
        await fixture.whenStable();
        expect(file(original.path)?.getAttribute('aria-pressed')).toBe('true');
        const refresh = editor.assets();
        resolve([moved]);
        await refresh;
        await fixture.whenStable();
        expect(file(moved.path)?.getAttribute('aria-pressed')).toBe('true');
        expect(file(original.path)).toBeNull();
    });

    it('keeps catalogue selection by identity after an asset move and instantiates catalogued prefabs', async () => {
        const prefab: ModelAsset = {name: 'Gameplay actor', path: 'prefabs/actor.json', kind: 'prefab', asset_id: 'prefab-id'};
        const panel = await createPanel({models: [{...robot, asset_id: 'robot-id'}, prefab]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        panel.modelAssets.set([{...robot, path: 'props/moved.glb', asset_id: 'robot-id'}, prefab]);
        await panel.fixture.whenStable();
        expect(panel.file('props/moved.glb').getAttribute('aria-pressed')).toBe('true');
        panel.button('Up').click();
        await panel.fixture.whenStable();
        panel.button('prefabs').click();
        await panel.fixture.whenStable();
        panel.file(prefab.path).click();
        await panel.fixture.whenStable();
        panel.button('Place as Copy').click();
        await panel.fixture.whenStable();
        expect(panel.loadPrefab).toHaveBeenCalledExactlyOnceWith('prefabs/actor.json', [0, 0, 0], 1, 1);
        expect(panel.importModel).not.toHaveBeenCalled();
    });
    it('navigates directly to ancestors, moves focus to the current crumb, and resets on project replacement', async () => {
        const ramp: ModelAsset = {name: 'Ramp', path: 'props/outdoor/stairs/ramp.glb', asset_id: 'ramp-id'};
        const panel = await createPanel({models: [ramp]});
        for (const name of ['props', 'outdoor', 'stairs']) {
            panel.button(name).click();
            await panel.fixture.whenStable();
        }
        panel.file(ramp.path).click();
        await panel.fixture.whenStable();
        const nav = panel.root.querySelector('[aria-label="Asset folders"]')!;
        const currentCrumb = () => nav.querySelector('[aria-current="location"]');
        expect(currentCrumb()?.textContent).toBe('stairs');
        const props = [...nav.querySelectorAll('button')].find(button => button.textContent.trim() === 'props')!;
        props.focus();
        props.click();
        await panel.fixture.whenStable();
        expect(currentCrumb()?.textContent).toBe('props');
        expect(panel.root.ownerDocument.activeElement).toBe(currentCrumb());
        expect(panel.root.querySelector('[aria-label="Selected asset"]')).toBeNull();
        expect(panel.button('outdoor')).toBeTruthy();

        panel.button('Assets').click();
        await panel.fixture.whenStable();
        expect(currentCrumb()?.textContent).toBe('Assets');
        expect(panel.root.ownerDocument.activeElement).toBe(currentCrumb());
        expect(panel.button('Up').disabled).toBe(true);

        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.workspaceGeneration.set(2);
        await panel.fixture.whenStable();
        expect(currentCrumb()?.textContent).toBe('Assets');
        expect(panel.button('props')).toBeTruthy();
    });


    it('goes Back and Forward between sibling folder visits, separately from Up', async () => {
        const ramp: ModelAsset = {name: 'Ramp', path: 'props/outdoor/ramp.glb', asset_id: 'ramp-id'};
        const gate: ModelAsset = {name: 'Gate', path: 'props/indoor/gate.glb', asset_id: 'gate-id'};
        const panel = await createPanel({models: [ramp, gate]});
        const visits: AssetsFolderNavigation[] = [];
        panel.fixture.componentInstance.folderNavigated.subscribe(event => visits.push(event));
        const current = () => panel.root.querySelector('[aria-current="location"]')?.textContent;
        const navigate = async (...labels: string[]) => {
            for (const label of labels) {
                panel.button(label).click();
                await panel.fixture.whenStable();
            }
        };

        expect(panel.button('Back').disabled).toBe(true);
        expect(panel.button('Forward').disabled).toBe(true);
        await navigate('props', 'outdoor', 'Up', 'indoor', 'Back', 'Back');
        expect(current()).toBe('outdoor');
        expect(panel.file(ramp.path)).toBeTruthy();
        await navigate('Forward', 'Forward');
        expect(current()).toBe('indoor');
        expect(panel.button('Forward').disabled).toBe(true);
        expect(visits).toEqual([
            {previous: '', current: 'props'},
            {previous: 'props', current: 'props/outdoor'},
            {previous: 'props/outdoor', current: 'props'},
            {previous: 'props', current: 'props/indoor'},
            {previous: 'props/indoor', current: 'props', direction: 'back'},
            {previous: 'props', current: 'props/outdoor', direction: 'back'},
            {previous: 'props/outdoor', current: 'props', direction: 'forward'},
            {previous: 'props', current: 'props/indoor', direction: 'forward'},
        ]);

        await navigate('Back', 'outdoor');
        expect(panel.button('Forward').disabled).toBe(true);
        await navigate('Back', 'Back', 'Back');
        expect(current()).toBe('props');
        const back = panel.button('Back');
        back.focus();
        await navigate('Back');
        expect(current()).toBe('Assets');
        expect(back.disabled).toBe(true);
        expect(panel.root.ownerDocument.activeElement).toBe(panel.root.querySelector('[aria-current="location"]'));
    });

    it('replays a validated folder without emitting, while keeping project-wide search and visible selection', async () => {
        const panel = await createPanel();
        const visits: AssetsFolderNavigation[] = [];
        const component = panel.fixture.componentInstance;
        component.folderNavigated.subscribe(event => visits.push(event));

        for (const label of ['props', 'Up', 'scenes']) {
            panel.button(label).click();
            await panel.fixture.whenStable();
        }
        await panel.search('robot');
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        expect(component.replayFolder('missing')).toBe(false);
        expect(component.replayFolder('scenes')).toBe(false);
        expect(component.replayFolder('')).toBe(true);
        await panel.fixture.whenStable();
        expect(visits).toHaveLength(3);
        expect(panel.button('Forward').disabled).toBe(false);
        expect(panel.root.querySelector<HTMLInputElement>('input[aria-label="Search Assets"]')?.value).toBe('robot');
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');

        panel.button('Forward').click();
        await panel.fixture.whenStable();
        expect(visits.at(-1)).toEqual({previous: '', current: 'scenes', direction: 'forward'});
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');

        panel.workspaceGeneration.set(2);
        await panel.fixture.whenStable();
        expect(panel.button('Back').disabled).toBe(true);
        expect(panel.button('Forward').disabled).toBe(true);
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('Assets');
    });

    it('skips deleted folders in history after the asset catalog updates', async () => {
        const panel = await createPanel();
        for (const label of ['props', 'Up', 'scenes']) {
            panel.button(label).click();
            await panel.fixture.whenStable();
        }
        panel.modelAssets.set([]);
        await panel.fixture.whenStable();
        panel.button('Back').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('Assets');
        expect(panel.button('Back').disabled).toBe(true);
        expect(panel.button('Forward').disabled).toBe(false);
        expect(panel.fixture.componentInstance.replayFolder('props')).toBe(false);
    });

    it('discovers props automatically and keeps the current folder and selected file when refreshed', async () => {
        const panel = await createPanel();
        expect(panel.assets).toHaveBeenCalledExactlyOnceWith(false);
        panel.button('scenes').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('scenes');

        panel.button('Up').click();
        await panel.fixture.whenStable();
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Refresh Assets').click();
        await panel.fixture.whenStable();
        expect(panel.assets).toHaveBeenCalledTimes(2);
        expect(panel.assets).toHaveBeenLastCalledWith(true);
        expect(panel.root.querySelector('[aria-current="location"]')?.textContent).toBe('props');
        expect(panel.file(robot.path).getAttribute('aria-pressed')).toBe('true');
        expect(panel.root.querySelector('.asset-details')?.textContent).toContain(robot.path);
    });

    it('opens the selected scene through the shared review flow', async () => {
        const panel = await createPanel();
        panel.current.update(value => ({...value, dirty: true}));
        panel.button('scenes').click();
        await panel.fixture.whenStable();
        expect(panel.file('scenes/main.json').textContent).toContain('Active');
        panel.file('scenes/courtyard.json').click();
        await panel.fixture.whenStable();
        panel.button('Open Scene').click();
        await panel.fixture.whenStable();

        expect(panel.request).toHaveBeenCalledExactlyOnceWith('courtyard');
        expect(panel.current().dirty).toBe(true);
        expect(panel.importModel).not.toHaveBeenCalled();
        expect(panel.file('scenes/courtyard.json').textContent).toContain('Active');
        expect(panel.button('Open Scene').disabled).toBe(true);
        expect(panel.root.querySelector('[role="status"]')).toBeNull();
    });

    it('hands models and scene files to their drag entry points while excluding the active scene', async () => {
        const panel = await createPanel();
        panel.button('props').click();
        await panel.fixture.whenStable();
        const propPointer = new MouseEvent('pointerdown', {button: 0});
        panel.file(robot.path).dispatchEvent(propPointer);
        expect(panel.drag.candidate).toHaveBeenCalledExactlyOnceWith(robot.path, propPointer);

        panel.button('Up').click();
        await panel.fixture.whenStable();
        panel.button('scenes').click();
        await panel.fixture.whenStable();
        const scenePointer = new MouseEvent('pointerdown', {button: 0});
        panel.file('scenes/main.json').dispatchEvent(scenePointer);
        expect(panel.drag.candidateScene).not.toHaveBeenCalled();
        panel.file('scenes/courtyard.json').dispatchEvent(scenePointer);
        expect(panel.drag.candidateScene).toHaveBeenCalledExactlyOnceWith('courtyard', scenePointer, expect.any(Function));
        expect(panel.request).not.toHaveBeenCalled();

        const open = panel.drag.candidateScene.mock.calls[0][2] as () => Promise<boolean>;
        expect(await open()).toBe(true);
        expect(panel.request).toHaveBeenCalledExactlyOnceWith('courtyard');
    });

    it('adds a catalogued model to the active scene at the origin', async () => {
        const panel = await createPanel({models: [robot]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Add to Scene').click();
        await panel.fixture.whenStable();

        expect(panel.importModel).toHaveBeenCalledExactlyOnceWith('props/robot.glb', [0, 0, 0], 1, 1);
        expect(panel.assets).not.toHaveBeenCalled();
        expect(panel.current().dirty).toBe(true);
        expect(panel.root.querySelector('[role="status"]')?.textContent).toContain('Added Robot');
    });

    it('shows an import error and permits retrying the same selected model', async () => {
        const panel = await createPanel({models: [robot]});
        panel.importModel.mockRejectedValueOnce(new Error('The model could not be loaded.'));
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Add to Scene').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('The model could not be loaded.');
        expect(panel.button('Add to Scene').disabled).toBe(false);

        panel.button('Add to Scene').click();
        await panel.fixture.whenStable();
        expect(panel.importModel).toHaveBeenCalledTimes(2);
        expect(panel.root.querySelector('[role="alert"]')).toBeNull();
        expect(panel.root.querySelector('[role="status"]')?.textContent).toContain('Added Robot');
    });

    it('blocks mutations during Play, opening, and unrelated backend work', async () => {
        const panel = await createPanel({models: [robot]});
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        panel.current.update(value => ({...value, mode: 'play'}));
        await panel.fixture.whenStable();
        expect(panel.button('Add to Scene').disabled).toBe(true);
        expect(panel.button('Refresh Assets').disabled).toBe(true);
        panel.button('Add to Scene').click();
        expect(panel.importModel).not.toHaveBeenCalled();

        panel.current.update(value => ({...value, mode: 'edit'}));
        panel.fixture.componentRef.setInput('opening', true);
        await panel.fixture.whenStable();
        expect(panel.button('Add to Scene').disabled).toBe(true);
        panel.fixture.componentRef.setInput('opening', false);
        panel.busy.set(true);
        await panel.fixture.whenStable();
        expect(panel.button('Add to Scene').disabled).toBe(true);
        panel.busy.set(false);
        await panel.fixture.whenStable();
        expect(panel.button('Add to Scene').disabled).toBe(false);
    });

    it('settles an owned field edit before adding a model and prevents duplicate actions', async () => {
        let release!: () => void;
        const settled = new Promise<void>(resolve => release = resolve);
        const withCommittedEdit = vi.fn(async (action: () => Promise<void>) => {
            await settled;
            await action();
            return true;
        });
        const panel = await createPanel({models: [robot], editing: {
            ready: signal(true), error: signal(null), withCommittedEdit,
        }});
        panel.busy.set(true);
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        expect(panel.button('Add to Scene').disabled).toBe(false);
        panel.button('Add to Scene').click();
        await panel.fixture.whenStable();
        expect(withCommittedEdit).toHaveBeenCalledOnce();
        expect(panel.importModel).not.toHaveBeenCalled();
        expect(panel.button('Add to Scene').disabled).toBe(true);
        panel.button('Add to Scene').click();
        release();
        await withCommittedEdit.mock.results[0].value;
        await panel.fixture.whenStable();

        expect(panel.importModel).toHaveBeenCalledExactlyOnceWith('props/robot.glb', [0, 0, 0], 1, 1);
        expect(withCommittedEdit).toHaveBeenCalledOnce();
    });

    it('surfaces a failed field commit instead of starting the asset action', async () => {
        const panel = await createPanel({models: [robot], editing: {
            ready: signal(true), error: signal('Could not commit the transform.'),
            withCommittedEdit: vi.fn(async () => false),
        }});
        panel.button('props').click();
        await panel.fixture.whenStable();
        panel.file(robot.path).click();
        await panel.fixture.whenStable();
        panel.button('Add to Scene').click();
        await panel.fixture.whenStable();

        expect(panel.importModel).not.toHaveBeenCalled();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('Could not commit the transform.');
        expect(panel.button('Add to Scene').disabled).toBe(false);
    });
});
