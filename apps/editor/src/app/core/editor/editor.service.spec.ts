import {TestBed} from '@angular/core/testing';
import {invoke, isTauri} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {vi} from 'vitest';
import {EditorService} from './editor.service';
import type {ClipAssetDocument, ClipTimelineDraft} from './authored-clip.models';
import {applyEditorUpdate} from './editor-updates';
import {snapshot} from './fixtures/editor-snapshot';
import type {ComponentRecord, ComponentTypeDescriptor, TerrainTileAttachment} from './editor-components';
import type {
    Camera,
    CommandReceipt,
    EditorCapabilities,
    EditorCommandUpdate,
    EditorSnapshot,
    GameplayModuleDescriptor,
    Light,
    ModelAsset,
    SceneEntity,
    ViewportBounds,
    ViewportStatus,
} from './editor.models';
import {CommandBuilder} from './editor.models';
import type {ProbeGridBakeScope} from './probe-grid.models';
import type {EnvironmentValues} from './environment-profiles.models';
import type {PlaytestRouteSummary} from './playtest.models';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), isTauri: vi.fn(() => true)}));
vi.mock('@tauri-apps/api/event', () => ({listen: vi.fn()}));

it('preserves the native camera owner and rejects numbers that cannot cross IPC intact', () => {
    const sample = {
        workspace_generation: 14, run_id: 'run-7', scene_generation: 3,
        yaw_delta: 0.3, pitch_delta: -0.2, log_distance_delta: 0.1,
    };
    expect(CommandBuilder.playCameraInput(sample)).toEqual({type: 'set_play_camera_input', ...sample});
    expect(() => CommandBuilder.playCameraInput({
        ...sample,
        scene_generation: Number.MAX_SAFE_INTEGER + 1
    })).toThrow(RangeError);
    expect(() => CommandBuilder.playCameraInput({...sample, workspace_generation: -1})).toThrow(RangeError);
    expect(() => CommandBuilder.playCameraInput({...sample, yaw_delta: NaN})).toThrow(RangeError);
});

function receipt(next: EditorSnapshot): CommandReceipt {
    return {
        revision: next.revision,
        scene_revision: next.scene_revision,
        change_cursor: next.revision,
        active_scene_id: next.active_scene_id,
        affected_scenes: [next.active_scene_id],
        state_changed: true,
        project_changed: false,
        changes: {
            changed_entities: [],
            removed_entities: [],
            camera_changed: false,
            lights_changed: false,
            topology_changed: false,
            full_resync: false,
        },
    };
}

function commandUpdate(next: EditorSnapshot): EditorCommandUpdate {
    return {kind: 'snapshot', snapshot: next, receipt: receipt(next)};
}

it('accepts oriented and compound collider edits in both views of a native entity delta', () => {
    const object = entity('arch');
    const current = snapshot(1);
    const previous = {...current, document: {...current.document, entities: [object]}};
    const next = snapshot(2);
    const outcome = receipt(next);
    const box = {kind: 'oriented_box', half_extents: [.3, 1, .25], offset: [0, 0, 0]};
    const part = {...box, rotation: [0, .5, 0]};
    const compound = {kind: 'compound', offset: [0, 0, 0], parts: [part,
        {kind: 'sphere', radius: .4, offset: [1, 0, 0]}]};
    const read = (projection: unknown, component: unknown) => {
        const view = {id: 'shape', schema_version: 1, enabled: true, data: {kind: 'collider', collider: component}};
        return applyEditorUpdate(previous, {kind: 'delta', state: next,
            receipt: {...outcome, changes: {...outcome.changes, changed_entities: [object.key]}},
            entities: [{...object, collider: projection, component_views: [view]}], camera: null, lights: null,
        }).document.entities[0];
    };
    for (const collider of [box, compound]) {
        expect(read(collider, collider)).toMatchObject({collider, component_views: [{data: {collider}}]});
    }
    for (const collider of [
        {...box, half_extents: [.3, 1e-60, .25]}, {...box, rotation: [0, 0, 0]},
        {...compound, parts: []}, {...compound, parts: Array.from({length: 17}, () => part)},
        {...compound, parts: [compound]}, {...compound, parts: [{...part, rotation: [0, Infinity, 0]}]},
        {...compound, parts: [{...part, interaction: {sensor: true}}]},
    ]) {
        expect(() => read(collider, box)).toThrow('inconsistent');
        expect(() => read(box, collider)).toThrow('inconsistent');
    }
});

it('preserves scene folders from a snapshot', () => {
    const previous = snapshot(1);
    const next = snapshot(2);
    const document = {
        ...next.document,
        organization: {
            folders: [{id: 'floor', name: 'Floor'}, {id: 'stone', name: 'Stone', parent: 'floor'}],
            root_membership: {},
        },
    };
    expect(applyEditorUpdate(previous, commandUpdate({...next, document})).document.organization)
        .toEqual(document.organization);
});

it('rejects a cyclic organization before accepting a snapshot', () => {
    const next = snapshot(2);
    const document = {
        ...next.document,
        organization: {
            folders: [{id: 'floor', name: 'Floor', parent: 'stone'}, {id: 'stone', name: 'Stone', parent: 'floor'}],
            root_membership: {},
        },
    };
    expect(() => applyEditorUpdate(snapshot(1), commandUpdate({...next, document}))).toThrow('inconsistent');
});

it('preserves a Camera object alongside scene folders and the native game-camera projection', () => {
    const next = snapshot(2);
    const camera: SceneEntity = {
        key: 'scene-camera',
        name: 'Camera',
        model_path: '__no_mesh__.glb',
        renderable: false,
        transform: {position: [0, 2, 3], rotation: [0, 0, 0], scale: [1, 1, 1]},
        camera: {
            id: 'scene-camera-component',
            enabled: true,
            settings: {
                lens: {vertical_fov: 1, near: 0.1, far: 100},
                rig: {mode: 'fixed'},
            },
        },
    };
    const document = {
        ...next.document,
        default_game_camera: camera.key,
        entities: [camera],
        organization: {folders: [{id: 'floor', name: 'Floor'}], root_membership: {}},
    };
    expect(applyEditorUpdate(snapshot(1), commandUpdate({...next, document})).document).toEqual(document);
    expect(() => applyEditorUpdate(snapshot(1), commandUpdate({
        ...next, document: {...document, default_game_camera: 'removed-camera'},
    }))).toThrow('inconsistent');
});

it('reads the authored Scene camera projection and rejects out-of-range wire values', () => {
    const previous = snapshot(1);
    const next = snapshot(2);
    const projection = {mode: 'orthographic', vertical_height: 6} as const;
    const orthographic = {...next.document.camera, projection};
    const document = {...next.document, camera: orthographic};
    expect(applyEditorUpdate(previous, commandUpdate({...next, document})).document.camera).toEqual(orthographic);
    for (const vertical_height of [0, 1e-8, 1e40]) {
        const camera = {...orthographic, projection: {...projection, vertical_height}};
        expect(() => applyEditorUpdate(previous, commandUpdate({...next, document: {...document, camera}})))
            .toThrow('inconsistent');
    }
});

function delta(
    next: EditorSnapshot,
    entities: readonly SceneEntity[] = [],
    camera: Camera | null = null,
    lights: readonly Light[] | null = null,
): EditorCommandUpdate {
    const {document: _document, project: _project, ...state} = next;
    const result = receipt(next);
    return {
        kind: 'delta',
        state,
        entities,
        camera,
        lights,
        receipt: {
            ...result,
            changes: {
                ...result.changes,
                changed_entities: entities.map((entity) => entity.key),
                camera_changed: camera !== null,
                lights_changed: lights !== null,
            },
        },
    };
}

it('applies an empty organization delta when the last folder is removed', () => {
    const initial = snapshot(1);
    const previous: EditorSnapshot = {
        ...initial,
        document: {
            ...initial.document,
            organization: {folders: [{id: 'floor', name: 'Floor'}], root_membership: {}},
        },
    };
    const next = delta(snapshot(2));
    const update = {
        ...next,
        receipt: {...next.receipt, organization_changed: true},
        organization: {folders: [], root_membership: {}},
    };
    const result = applyEditorUpdate(previous, update);
    expect(result.document.organization).toEqual(update.organization);
    expect(result.document.entities).toBe(previous.document.entities);
    expect(() => applyEditorUpdate(previous, {...update, organization: undefined})).toThrow('inconsistent');
    expect(applyEditorUpdate(initial, update).document.organization).toEqual(update.organization);
});

function entity(key: string): SceneEntity {
    return {
        key,
        name: key,
        model_path: 'props/robot.glb',
        renderable: true,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
    };
}

const capabilities: EditorCapabilities = {
    protocol_version: 2,
    scene_schema_version: 1,
    commands: [],
    max_selection: 4096,
    max_history_entries: 128,
    history_budget_bytes: 16 * 1024 * 1024,
    embedded_viewport_supported: true,
    incremental_commands: true,
};
const gameplayModule: GameplayModuleDescriptor = {
    id: 'alternate_game', label: 'Alternate game', description: 'Reach the goal.',
    default_roles: [{name: 'goal', label: 'Goal', requirement_hint: 'Choose the goal marker.'}],
    scene_roles: {finish: []},
};
const status: ViewportStatus = {
    attached: true,
    visible: true,
    width: 800,
    height: 600,
    draw_calls: 0,
    instances: 0,
    triangles: 0,
    gpu_time_ms: null,
    gpu_timestamps_supported: false,
    error: null,
};
const bounds: ViewportBounds = {x: 0, y: 0, width: 800, height: 600, visible: true};

function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (reason: unknown) => void;
    const promise = new Promise<T>((done, fail) => {
        resolve = done;
        reject = fail;
    });
    return {promise, resolve, reject};
}

describe('EditorService native command and viewport queues', () => {
    beforeEach(() => {
        vi.mocked(invoke).mockReset();
        vi.mocked(isTauri).mockReturnValue(true);
        vi.mocked(listen).mockReset().mockResolvedValue(vi.fn());
        TestBed.configureTestingModule({providers: [EditorService]});
    });

    it('requests bounded previews only from a capable host and sends its own workspace generation', async () => {
        const service = TestBed.inject(EditorService);
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(2));
        await service.open('assets', 'scenes/main.json');
        expect(await service.assetThumbnail('mesh.glb')).toBeNull();
        const image = 'data:image/png;base64,AA==';
        vi.mocked(invoke).mockResolvedValueOnce({...capabilities, asset_thumbnails: true})
            .mockResolvedValueOnce({workspace_generation: 91, revision: 2}).mockResolvedValueOnce(image);
        await service.loadCapabilities();
        expect(await service.assetThumbnail('mesh.glb', true)).toBe(image);
        expect(invoke).toHaveBeenLastCalledWith('editor_asset_thumbnail', {
            expectedGeneration: 91, path: 'mesh.glb', material: true,
        });
    });

    it('checks Rust source with exact native scope without queueing an edit or publishing state', async () => {
        const service = TestBed.inject(EditorService);
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(7));
        await service.open('assets', 'scenes/main.json');
        const opened = service.snapshot();
        const scope = {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 17, revision: 7};
        const response = deferred<{elapsed_ms: number; wasm_bytes: number}>();
        vi.mocked(invoke).mockClear().mockReturnValueOnce(response.promise);
        const checking = service.checkRustScript('scripts/test.rs', '// unsaved', scope);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_check_rust_script', {
            destinationPath: 'scripts/test.rs', source: '// unsaved', expectedGeneration: 17, expectedRevision: 7,
        });
        expect(service.busy()).toBe(false);
        response.resolve({elapsed_ms: 34, wasm_bytes: 720});
        await expect(checking).resolves.toEqual({elapsed_ms: 34, wasm_bytes: 720});
        expect(service.snapshot()).toBe(opened);

        const diagnostics = 'error: expected item\n --> scripts/test.rs:1:1';
        vi.mocked(invoke).mockRejectedValueOnce(diagnostics);
        await expect(service.checkRustScript('scripts/test.rs', 'invalid', scope)).rejects.toThrow(diagnostics);
        vi.mocked(invoke).mockResolvedValueOnce({elapsed_ms: 0, wasm_bytes: 0});
        await expect(service.checkRustScript('scripts/test.rs', '// unsaved', scope)).rejects.toThrow('invalid result');
        expect(service.error()).toBeNull();
        expect(service.snapshot()).toBe(opened);
    });

    it('rejects incompatible snapshots before replacing a workspace or publishing recovery data', async () => {
        const service = TestBed.inject(EditorService);
        const current = snapshot(3);
        const next = snapshot(4);
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce({...next, project: {...next.project, schema_version: 3}})
            .mockRejectedValueOnce(new Error('Invalid scene'))
            .mockResolvedValueOnce({...next, document: {...next.document, schema_version: 8}});
        await service.open('assets', 'current.json');
        const generation = service.workspaceGeneration();
        await expect(service.open('assets', 'other.json')).rejects.toThrow('incompatible');
        expect(service.workspaceGeneration()).toBe(generation);
        await expect(service.reload()).rejects.toThrow('Invalid scene');
        expect(service.workspaceGeneration()).toBe(generation);
        expect(service.snapshot()).toBe(current);
    });

    it('keeps the last good workspace when a v1 open or recovery lacks required data', async () => {
        const service = TestBed.inject(EditorService);
        const current = snapshot(3);
        const next = snapshot(4);
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce({...next, project: {...next.project, scenes: undefined}})
            .mockRejectedValueOnce(new Error('Failed reload'))
            .mockResolvedValueOnce({...next, document: {...next.document, bindings: undefined}});
        await service.open('assets', 'current.json');
        const generation = service.workspaceGeneration();
        await expect(service.openProject('other/project.json')).rejects.toThrow('incompatible');
        expect(service.workspaceGeneration()).toBe(generation);
        expect(service.snapshot()).toBe(current);
        await expect(service.reload()).rejects.toThrow('Failed reload');
        expect(service.snapshot()).toBe(current);
    });

    it('rejects obsolete clips and missing or duplicate key identities at the native boundary', async () => {
        const service = TestBed.inject(EditorService);
        const generation = service.workspaceGeneration();
        const key = {id: 'start', at: 0, value: [0, 0, 0]};
        const sample = (schema_version: number, keys: unknown[]) => ({
            clip: {schema_version, tracks: [{track: {kind: 'local_position', keys}}]},
        });
        vi.mocked(invoke)
            .mockResolvedValueOnce(sample(2, [key]))
            .mockResolvedValueOnce(sample(1, [{at: 0, value: [0, 0, 0]}]))
            .mockResolvedValueOnce(sample(1, [key, {...key, at: 500}]));
        await expect(service.openAuthoredClip('bell', generation)).rejects.toThrow('incompatible');
        await expect(service.openClipTimelineDraft('bell', generation, 1)).rejects.toThrow('unique, stable IDs');
        await expect(service.editClipTimelineDraft('bell', 1, {type: 'undo'}, generation))
            .rejects.toThrow('unique, stable IDs');
    });

    it('publishes a clip catalog change for both accepted clip saves and skips ordinary snapshots and failed saves', async () => {
        const asset = {
            asset_id: '90000000-0000-4000-8000-000000000053', path: 'animations/bell.clip.json',
            fingerprint: 'a'.repeat(64), revision: 1,
        };
        const document: ClipAssetDocument = {
            asset, workspace_generation: 5, clip: {
                schema_version: 1, name: 'Bell', owner: {kind: 'scene', scene_id: 'main'},
                duration_ticks: 500, tracks: [{
                    target: {kind: 'scene', entity_key: 'bell'},
                    track: {kind: 'local_position', interpolation: 'linear', keys: [{id: 'ring', at: 0, value: [0, 0, 0]}]},
                }],
            },
        };
        const draft: ClipTimelineDraft = {
            ...document, draft_id: 'draft', draft_revision: 3, dirty: false, can_undo: false, can_redo: false,
        };
        vi.mocked(invoke)
            .mockResolvedValueOnce({document, snapshot: snapshot(1)})
            .mockResolvedValueOnce(snapshot(2))
            .mockResolvedValueOnce({draft, snapshot: snapshot(3)})
            .mockRejectedValueOnce(new Error('Asset changed'))
            .mockResolvedValueOnce(snapshot(3));
        const service = TestBed.inject(EditorService);
        const generation = service.workspaceGeneration();
        expect(service.authoredClipCatalogVersion()).toBe(0);
        await service.saveAuthoredClip(asset.path, document.clip, null, {workspaceGeneration: generation, nativeGeneration: 17, revision: 0});
        expect(invoke).toHaveBeenLastCalledWith('editor_save_authored_clip', {
            path: asset.path, clip: document.clip, replacement: null, expectedRevision: 0, expectedGeneration: 17,
        });
        expect(service.authoredClipCatalogVersion()).toBe(1);
        await service.refresh();
        expect(service.authoredClipCatalogVersion()).toBe(1);
        await service.saveClipTimelineDraft(draft.draft_id, 2, generation, 2);
        expect(service.authoredClipCatalogVersion()).toBe(2);
        await expect(service.saveAuthoredClip(asset.path, document.clip, null, {workspaceGeneration: generation, nativeGeneration: 17, revision: 3}))
            .rejects.toThrow('Asset changed');
        expect(service.authoredClipCatalogVersion()).toBe(2);
    });

    it('requests an explicit mesh graph conversion and accepts only version 2 shader graphs', async () => {
        const service = TestBed.inject(EditorService);
        const graph = {version: 1, domain: 'shader', nodes: [], connections: []} as const;
        const converted = {version: 2, base_color: 'swatch',
            nodes: [{op: 'color', value: [1, 0, 0], id: 'swatch', position: {x: 0, y: 10}}]};
        vi.mocked(invoke).mockResolvedValueOnce(converted).mockResolvedValueOnce(graph);
        await expect(service.migrateShaderGraph(graph, service.workspaceGeneration())).resolves.toEqual(converted);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_migrate_shader_graph', {graph});
        await expect(service.migrateShaderGraph(graph, service.workspaceGeneration())).rejects.toThrow('version 2');
        expect(service.snapshot()).toBeNull();
    });

    it('previews the entire material draft and checks the reflected types and RGB bytes without publishing', async () => {
        const service = TestBed.inject(EditorService);
        const generation = service.workspaceGeneration();
        const definition = {schema_version: 1, parameters: {saturation: {type: 'float', value: 1}},
            effect: {version: 1, expressions: [{op: 'base'}], base_color: 0}} as const;
        const preview = {size: 48, rgb: Array(48 * 48 * 3).fill(42),
            reflection: {registers: ['color'], parameters: {}}};
        vi.mocked(invoke).mockResolvedValueOnce(preview)
            .mockResolvedValueOnce({...preview, rgb: [0, 1, 2]})
            .mockResolvedValueOnce({...preview, rgb: [256, ...preview.rgb.slice(1)]})
            .mockResolvedValueOnce({...preview, reflection: {registers: ['texture'], parameters: {}}});
        await expect(service.previewMaterialEffect(definition, 0.5, generation)).resolves.toEqual(preview);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_preview_material_effect', {
            source: JSON.stringify(definition), seconds: 0.5,
        });
        await expect(service.previewMaterialEffect(definition, 0, generation)).rejects.toThrow('invalid effect image');
        await expect(service.previewMaterialEffect(definition, 0, generation)).rejects.toThrow('invalid effect image');
        await expect(service.previewMaterialEffect(definition, 0, generation)).rejects.toThrow('register types');
        expect(service.snapshot()).toBeNull();
    });

    it('publishes materials by fingerprint and adopts the catalog revision before assignment', async () => {
        const service = TestBed.inject(EditorService);
        const scope = {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 17, revision: 4};
        const expected = {expectedGeneration: 17, expectedRevision: 4};
        const entry = {id: '11111111-1111-4111-8111-111111111111', path: 'materials/stone.material.json',
            fingerprint: 'b'.repeat(64)};
        const definition = {schema_version: 1, parameters: {saturation: {type: 'float', value: 0}}} as const;
        const asset = {...entry, definition};
        vi.mocked(invoke).mockResolvedValueOnce([entry]).mockResolvedValueOnce(asset)
            .mockResolvedValueOnce(asset).mockResolvedValueOnce(snapshot(5)).mockRejectedValueOnce(new Error('Material changed'));
        expect(await service.listMaterials(scope)).toEqual([entry]);
        expect(invoke).toHaveBeenLastCalledWith('editor_list_materials', expected);
        expect(await service.openMaterial(entry.id, scope)).toEqual(asset);
        expect(invoke).toHaveBeenLastCalledWith('editor_load_material', {...expected, assetId: entry.id});
        await service.saveMaterial(entry.path, definition, null, scope);
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_save_material', {
            ...expected, path: entry.path, definition, assetId: null, expectedFingerprint: null,
        });
        expect(service.snapshot()?.revision).toBe(5);
        await expect(service.saveMaterial(null, definition, asset, {...scope, revision: 5})).rejects.toThrow('Material changed');
        expect(invoke).toHaveBeenLastCalledWith('editor_save_material', {
            ...expected, expectedRevision: 5, path: null, definition, assetId: entry.id, expectedFingerprint: entry.fingerprint,
        });
        expect(service.snapshot()?.revision).toBe(5);
    });

    it('reads native scene creation scope and passes its exact generation and revision to the write', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce({workspace_generation: 17, revision: 4})
            .mockResolvedValueOnce(snapshot(5));
        const service = TestBed.inject(EditorService);
        const workspaceGeneration = service.workspaceGeneration();
        const scope = await service.authoringScope(workspaceGeneration);
        expect(scope).toEqual({workspaceGeneration, nativeGeneration: 17, revision: 4});
        await service.createScene('scenes/study.json', scope);

        expect(invoke).toHaveBeenNthCalledWith(1, 'editor_authoring_scope', undefined);
        expect(invoke).toHaveBeenNthCalledWith(2, 'editor_create_scene', {
            path: 'scenes/study.json', expectedGeneration: 17, expectedRevision: 4,
        });
    });

    it('binds Game Builder to the open project and publishes an approved snapshot exactly once', async () => {
        const service = TestBed.inject(EditorService);
        const editor = snapshot(4);
        const applied = snapshot(5);
        const data = {draft: {steps: ['camera']}, preview_hash: 'confirmed'};
        vi.mocked(invoke).mockResolvedValueOnce(editor)
            .mockResolvedValueOnce({workspace_generation: 17, revision: 4})
            .mockResolvedValueOnce(applied);
        await service.open('assets', 'scenes/main.json');
        const before = service.assetCatalogVersion();
        await service.gameBuilder('apply', data);
        expect(invoke).toHaveBeenCalledWith('editor_game_builder', {
            request: {action: 'apply', data, expected_generation: 17, expected_revision: 4},
        });
        expect(service.snapshot()).toEqual(applied);
        expect(service.assetCatalogVersion()).toBe(before + 1);
    });

    it('keeps play controls available while Game Builder checks readiness', async () => {
        const service = TestBed.inject(EditorService);
        const busy: boolean[] = [];
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(4))
            .mockImplementationOnce(async () => {
                busy.push(service.busy());
                return {workspace_generation: 17, revision: 4};
            })
            .mockImplementationOnce(async () => {
                busy.push(service.busy());
                return {player: true};
            });
        await service.open('assets', 'scenes/main.json');
        expect(await service.gameBuilder('status', {})).toEqual({player: true});
        expect(busy).toEqual([false, false]);
    });

    it('rejects Game Builder after the native scene has moved ahead', async () => {
        const service = TestBed.inject(EditorService);
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(3))
            .mockResolvedValueOnce({workspace_generation: 17, revision: 4})
            .mockResolvedValueOnce(snapshot(4));
        await service.open('assets', 'scenes/main.json');
        await expect(service.gameBuilder('apply', {})).rejects.toThrow('scene changed');
        expect(invoke).not.toHaveBeenCalledWith('editor_game_builder', expect.anything());
    });

    it('rejects an invalid native scene creation scope before any write', async () => {
        vi.mocked(invoke).mockResolvedValueOnce({workspace_generation: Number.MAX_SAFE_INTEGER + 1, revision: 0});
        const service = TestBed.inject(EditorService);
        await expect(service.authoringScope(service.workspaceGeneration())).rejects.toThrow('invalid authoring scope');
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_authoring_scope', undefined);
    });

    it('does not derive floor cells for a different selection that was queued ahead of the bake', async () => {
        const service = TestBed.inject(EditorService);
        const oldSelection = {...snapshot(7), selection: ['hall-floor']};
        const newSelection = {...snapshot(8), selection: ['tower-floor']};
        const refreshing = deferred<EditorSnapshot>();
        vi.mocked(invoke).mockResolvedValueOnce(oldSelection).mockReturnValueOnce(refreshing.promise)
            .mockResolvedValueOnce({workspace_generation: 17, revision: 8});
        await service.open('assets', 'scenes/main.json');
        const refresh = service.refresh();
        const bake = expect(service.navigationFloorCells(3)).rejects.toThrow('floor selection changed');
        refreshing.resolve(newSelection);
        await refresh;
        await bake;
        expect(invoke).not.toHaveBeenCalledWith('editor_navigation_floor_cells', expect.anything());
    });

    it('drops a floor bake result after a same-revision selection refresh', async () => {
        const service = TestBed.inject(EditorService);
        const oldSelection = {...snapshot(7), selection: ['hall-floor']};
        const response = deferred<unknown>();
        vi.mocked(invoke).mockResolvedValueOnce(oldSelection)
            .mockResolvedValueOnce({workspace_generation: 17, revision: 7})
            .mockReturnValueOnce(response.promise)
            .mockResolvedValueOnce({...oldSelection, selection: ['tower-floor']});
        await service.open('assets', 'scenes/main.json');
        const bake = expect(service.navigationFloorCells(3)).rejects.toThrow('floor selection changed');
        await vi.waitFor(() => expect(invoke).toHaveBeenLastCalledWith('editor_navigation_floor_cells', {
            clearanceHeight: 3, expectedGeneration: 17, expectedRevision: 7,
        }));
        await service.refresh();
        response.resolve([{id: 'hall-floor', min: [0, 0], max: [4, 4], floor_y: 0, ceiling_y: 3}]);
        await bake;
    });

    it('keeps the Input Actions catalog read from blocking scene edits', async () => {
        const catalog = deferred<readonly unknown[]>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(4))
            .mockReturnValueOnce(catalog.promise)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(commandUpdate(snapshot(5)));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const workspaceGeneration = service.workspaceGeneration();
        const listing = service.listInputActions({workspaceGeneration, nativeGeneration: 17, revision: 4});
        expect(invoke).toHaveBeenLastCalledWith('editor_list_input_actions', {
            expectedGeneration: 17,
            expectedRevision: 4
        });
        expect(service.busy()).toBe(false);
        await expect(service.execute({type: 'select', keys: ['a']}, workspaceGeneration, 4))
            .resolves.toMatchObject({revision: 5});
        catalog.resolve([]);
        await expect(listing).resolves.toEqual([]);
    });

    it('serializes document commands using the revision returned by the preceding command', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(4))
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(commandUpdate(snapshot(5)))
            .mockResolvedValueOnce(commandUpdate(snapshot(6)));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const first = service.execute({type: 'select', keys: ['a']});
        const second = service.execute({type: 'rename', key: 'a', name: 'Changed'});
        expect(service.pending()).toBe(2);
        expect(service.busy()).toBe(true);
        await Promise.all([first, second]);
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_execute_incremental', {
            request: {
                expected_revision: 4,
                command: {type: 'select', keys: ['a']},
            },
        });
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_execute_incremental', {
            request: {
                expected_revision: 5,
                command: {type: 'rename', key: 'a', name: 'Changed'},
            },
        });
        expect(service.snapshot()?.revision).toBe(6);
        expect(service.pending()).toBe(0);
        expect(service.busy()).toBe(false);
    });

    it('binds scene warming to its applied mode, workspace generation and document revision', async () => {
        vi.mocked(invoke).mockResolvedValueOnce(2).mockResolvedValueOnce(undefined);
        const service = TestBed.inject(EditorService);
        const modeRevision = await service.setSceneWarmingMode('models', 37);
        await service.warmScene('garden', 8, 37, modeRevision);
        expect(invoke).toHaveBeenNthCalledWith(1, 'editor_set_scene_warming_mode', {
            mode: 'models', expectedGeneration: 37,
        });
        expect(invoke).toHaveBeenNthCalledWith(2, 'editor_warm_scene', {
            sceneId: 'garden', expectedRevision: 8, expectedGeneration: 37, expectedModeRevision: 2,
        });
    });

    it.each(['reload', 'openProject'] as const)(
        'rejects queued role edits from the previous workspace after %s even when scene IDs match',
        async operation => {
            const base = snapshot(1);
            const initial = {...base, document: {...base.document, entities: [entity('a')]}};
            const reopened = {...initial, revision: 10, scene_revision: 10};
            const replacement = deferred<EditorSnapshot>();
            const assigned = {
                ...reopened,
                revision: 11,
                document: {...reopened.document, bindings: {player: 'a'}},
            };
            vi.mocked(invoke)
                .mockResolvedValueOnce(initial)
                .mockReturnValueOnce(replacement.promise)
                .mockResolvedValueOnce(capabilities)
                .mockResolvedValueOnce(commandUpdate(assigned));
            const service = TestBed.inject(EditorService);
            await service.openProject('first/project.json');
            const generation = service.workspaceGeneration();
            const replace = operation === 'reload'
                ? service.reload()
                : service.openProject('second/project.json');
            const command = {
                type: 'set_scene_binding', scene_id: 'main', name: 'player',
                target: {kind: 'assign', key: 'a'},
            } as const;
            const stale = service.execute(command, generation);
            const rejected = expect(stale).rejects.toThrow('The workspace changed');
            replacement.resolve(reopened);
            await replace;
            await rejected;
            expect(service.workspaceGeneration()).toBe(generation + 1);
            expect(service.snapshot()).toEqual(reopened);
            expect(service.error()).toBeNull();
            expect(vi.mocked(invoke).mock.calls.some(([name]) => name === 'editor_snapshot')).toBe(false);
            expect(vi.mocked(invoke).mock.calls.some(([name]) =>
                name === 'editor_execute' || name === 'editor_execute_incremental')).toBe(false);

            await service.execute(command, service.workspaceGeneration());
            expect(invoke).toHaveBeenLastCalledWith('editor_execute_incremental', {
                request: {expected_revision: 10, command},
            });
            expect(service.snapshot()?.document.bindings['player']).toBe('a');
            expect(service.error()).toBeNull();
        },
    );

    it('retains the captured revision for a queued whole-project update', async () => {
        const initial = snapshot(1);
        const changed = {...snapshot(2), project: {...initial.project, name: 'Concurrent project name'}};
        const preceding = deferred<EditorCommandUpdate>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(initial)
            .mockResolvedValueOnce(capabilities)
            .mockReturnValueOnce(preceding.promise)
            .mockRejectedValueOnce({code: 'conflict', message: 'The project revision changed.'})
            .mockResolvedValueOnce(changed);
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const first = service.execute({type: 'set_project', project: changed.project});
        const command = {type: 'set_project', project: {...initial.project, gameplay_module: 'alternate_game'}} as const;
        const moduleChange = service.execute(command, service.workspaceGeneration(), initial.revision);
        const rejected = expect(moduleChange).rejects.toThrow('The project revision changed.');
        preceding.resolve(commandUpdate(changed));
        await first;
        await rejected;
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_execute_incremental', {
            request: {expected_revision: 1, command},
        });
        expect(service.snapshot()?.project).toEqual(changed.project);
    });

    it('refreshes authoritative memory after a conflict without retrying the rejected edit', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce(capabilities)
            .mockRejectedValueOnce({
                code: 'conflict',
                message: 'This document changed elsewhere.',
                current_revision: 9,
            })
            .mockResolvedValueOnce(snapshot(9))
            .mockResolvedValueOnce(commandUpdate(snapshot(10)));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await expect(service.execute({type: 'delete_selection'})).rejects.toMatchObject({
            kind: 'conflict',
        });
        expect(service.snapshot()?.revision).toBe(9);
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_snapshot', undefined);
        expect(
            vi
                .mocked(invoke)
                .mock.calls.filter(([operation]) => operation === 'editor_execute_incremental'),
        ).toHaveLength(1);
        expect(vi.mocked(invoke).mock.calls.some(([operation]) => operation === 'editor_reload')).toBe(
            false,
        );
        await service.execute({type: 'undo'});
        expect(invoke).toHaveBeenLastCalledWith('editor_execute_incremental', {
            request: {expected_revision: 9, command: {type: 'undo'}},
        });
        expect(service.error()).toBeNull();
    });

    it('applies changed entities in document order while retaining unchanged references', async () => {
        const first = entity('first');
        const second = entity('second');
        const third = entity('third');
        const current = {
            ...snapshot(3),
            document: {...snapshot(3).document, entities: [first, second, third]},
        };
        const changedFirst = {...first, name: 'New first'};
        const changedThird = {...third, name: 'New third'};
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(
                delta({...current, revision: 4, scene_revision: 4, dirty: true}, [
                    changedThird,
                    changedFirst,
                ]),
            );
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const result = await service.execute({
            type: 'rename',
            key: first.key,
            name: changedFirst.name,
        });
        expect(result.document.entities).toEqual([changedFirst, second, changedThird]);
        expect(result.document.entities[1]).toBe(second);
        expect(result.document.camera).toBe(current.document.camera);
        expect(result.project).toBe(current.project);
        expect(current.document.entities[0]).toBe(first);
        expect(service.dirty()).toBe(true);
        expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
            'editor_open',
            'editor_capabilities',
            'editor_execute_incremental',
        ]);
    });

    it('accepts shared behaviors and the gameplay module in a fallback snapshot', async () => {
        const current = snapshot(3);
        const next: EditorSnapshot = {
            ...snapshot(4),
            project: {
                ...current.project,
                name: 'Changed project',
                gameplay_module: 'campaign',
                behavior_definitions: [{id: 'walk', settings: {kind: 'controlled_move', speed: 2, space: 'world'}}],
                behaviors: [{scene_id: 'main', behavior: {kind: 'shared', entity: 'new', definition: 'walk'}}],
            },
            document: {...current.document, entities: [entity('new')]},
        };
        const result = receipt(next);
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce({
                kind: 'snapshot',
                snapshot: next,
                receipt: {
                    ...result,
                    project_changed: true,
                    changes: {...result.changes, topology_changed: true, full_resync: true},
                },
            });
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        expect(await service.execute({type: 'undo'})).toBe(next);
        expect(service.snapshot()?.document.entities[0].key).toBe('new');
        expect(service.snapshot()?.project.name).toBe('Changed project');
        expect(service.snapshot()?.project.gameplay_module).toBe('campaign');
        expect(service.snapshot()?.project.behavior_definitions[0].id).toBe('walk');
        expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
            'editor_open',
            'editor_capabilities',
            'editor_execute_incremental',
        ]);
    });

    it('recovers from a fallback snapshot with a malformed gameplay module', async () => {
        const current = snapshot(3);
        const recovered = snapshot(4);
        const malformed = {
            ...recovered,
            project: {...recovered.project, gameplay_module: 1},
        };
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce({kind: 'snapshot', snapshot: malformed, receipt: receipt(recovered)})
            .mockResolvedValueOnce(recovered);

        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await expect(service.execute({type: 'undo'})).rejects.toMatchObject({kind: 'backend'});
        expect(service.snapshot()).toBe(recovered);
    });

    it('keeps the document for selection-only and no-op receipts while advancing queued revisions', async () => {
        const current = snapshot(3);
        const selected = {...current, revision: 4, selection: ['actor']};
        const noop = delta(selected);
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(delta(selected))
            .mockResolvedValueOnce({...noop, receipt: {...noop.receipt, state_changed: false}});
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const first = await service.execute({type: 'select', keys: ['actor']});
        const second = await service.execute({type: 'select', keys: ['actor']});
        expect(first.document).toBe(current.document);
        expect(second.document).toBe(current.document);
        expect(service.selection()).toEqual(['actor']);
        expect(invoke).toHaveBeenLastCalledWith('editor_execute_incremental', {
            request: {expected_revision: 4, command: {type: 'select', keys: ['actor']}},
        });
    });

    it('keeps the Play session identity when applying a runtime state delta', async () => {
        const playing: EditorSnapshot = {...snapshot(3), mode: 'play', play_session_id: 'play-1'};
        vi.mocked(invoke)
            .mockResolvedValueOnce(playing)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(delta({...playing, revision: 4, paused: true}));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const result = await service.execute({type: 'set_paused', paused: true});
        expect(result.play_session_id).toBe('play-1');
        expect(result.paused).toBe(true);
        expect(result.document).toBe(playing.document);
    });

    it('applies camera and light deltas without copying the entity array', async () => {
        const current = snapshot(3);
        const camera: Camera = {...current.document.camera, position: [1, 2, 3]};
        const lights: Light[] = [
            {
                key: 'sun',
                name: 'Sun',
                kind: 'directional',
                position: [0, 0, 0],
                direction: [0, -1, 0],
                color: [1, 1, 1],
                intensity: 2,
                range: 10,
            },
        ];
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(delta(snapshot(4), [], camera, lights));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        const result = await service.execute({type: 'undo'});
        expect(result.document.camera).toBe(camera);
        expect(result.document.lights).toBe(lights);
        expect(result.document.entities).toBe(current.document.entities);
    });

    it.each([
        'unknown entity',
        'missing entity',
        'duplicate entity',
        'bad revision',
        'topology change',
        'missing camera',
        'bad state',
        'bad Play session identity',
    ])(
        'resynchronizes an invalid delta (%s) without replaying the accepted command',
        async (failure) => {
            const actor = entity('actor');
            const current = {...snapshot(3), document: {...snapshot(3).document, entities: [actor]}};
            const update = delta(snapshot(4), [{...actor, name: 'Accepted'}]);
            if (update.kind !== 'delta') throw new Error('Expected delta fixture');
            const invalid =
                failure === 'unknown entity'
                    ? delta(snapshot(4), [entity('missing')])
                    : failure === 'missing entity'
                        ? {...update, entities: []}
                        : failure === 'duplicate entity'
                            ? {...update, entities: [actor, actor]}
                            : failure === 'bad revision'
                                ? {...update, state: {...update.state, revision: 2}}
                                : failure === 'topology change'
                                    ? {
                                        ...update,
                                        receipt: {
                                            ...update.receipt,
                                            changes: {...update.receipt.changes, topology_changed: true},
                                        },
                                    }
                                    : failure === 'missing camera'
                                        ? {
                                            ...update,
                                            receipt: {
                                                ...update.receipt,
                                                changes: {...update.receipt.changes, camera_changed: true},
                                            },
                                        }
                                        : failure === 'bad state'
                                            ? {...update, state: {...update.state, mode: 'broken'}}
                                            : {...update, state: {...update.state, mode: 'play', play_session_id: 42}};
            const recovered = {...current, revision: 4, scene_revision: 4};
            vi.mocked(invoke)
                .mockResolvedValueOnce(current)
                .mockResolvedValueOnce(capabilities)
                .mockResolvedValueOnce(invalid)
                .mockResolvedValueOnce(recovered);
            const service = TestBed.inject(EditorService);
            await service.open('assets', 'scene.json');
            await expect(
                service.execute({type: 'rename', key: actor.key, name: 'Accepted'}),
            ).rejects.toMatchObject({kind: 'backend'});
            expect(service.snapshot()).toBe(recovered);
            expect(current.document.entities[0]).toBe(actor);
            expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
                'editor_open',
                'editor_capabilities',
                'editor_execute_incremental',
                'editor_snapshot',
            ]);
            expect(service.pending()).toBe(0);
        },
    );

    it('retains known state when an accepted command loses its reply and recovery also fails', async () => {
        const current = snapshot(3);
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockRejectedValueOnce({
                code: 'internal',
                message: 'Reply serialization failed after the edit.',
            })
            .mockRejectedValueOnce('Recovery unavailable')
            .mockResolvedValueOnce(commandUpdate(snapshot(5)));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await expect(service.execute({type: 'undo'})).rejects.toMatchObject({kind: 'backend'});
        expect(service.snapshot()).toBe(current);
        expect(
            vi
                .mocked(invoke)
                .mock.calls.filter(([operation]) => operation === 'editor_execute_incremental'),
        ).toHaveLength(1);
        expect(service.pending()).toBe(0);
        await service.execute({type: 'redo'});
        expect(service.snapshot()?.revision).toBe(5);
    });

    it('uses structured error codes even when the message contains conflict wording', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockResolvedValueOnce(capabilities)
            .mockRejectedValueOnce({code: 'internal', message: 'Revision conflict reporting failed'})
            .mockResolvedValueOnce(snapshot(3));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await expect(service.execute({type: 'undo'})).rejects.toMatchObject({
            kind: 'backend',
            message: 'Revision conflict reporting failed',
        });
    });

    it('negotiates capabilities after opening before falling back to the legacy command path', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockResolvedValueOnce({...capabilities, incremental_commands: undefined})
            .mockResolvedValueOnce(snapshot(4));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await service.execute({type: 'undo'});
        expect(invoke).toHaveBeenLastCalledWith('editor_execute', {
            request: {expected_revision: 3, command: {type: 'undo'}},
        });
        expect(service.snapshot()?.revision).toBe(4);
    });

    it('preserves string conflict recovery for the legacy command endpoint', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockResolvedValueOnce({...capabilities, incremental_commands: false})
            .mockRejectedValueOnce('Revision conflict: current 9')
            .mockResolvedValueOnce(snapshot(9));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scene.json');
        await expect(service.execute({type: 'undo'})).rejects.toMatchObject({
            kind: 'conflict',
            operation: 'editor_execute',
        });
        expect(service.snapshot()?.revision).toBe(9);
        expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
            'editor_open',
            'editor_capabilities',
            'editor_execute',
            'editor_snapshot',
        ]);
    });

    it.each(['lights', 'document', 'project'])(
        'rejects malformed %s before publishing the command response',
        async (malformed) => {
            const current = snapshot(3);
            const next = snapshot(4);
            const invalid =
                malformed === 'lights'
                    ? {...delta(next, [], null, []), lights: [null]}
                    : commandUpdate({
                        ...next,
                        ...(malformed === 'document'
                            ? {document: {entities: []}}
                            : {project: {...next.project, schema_version: 2}}),
                    } as unknown as EditorSnapshot);
            const recovered = snapshot(4);
            vi.mocked(invoke)
                .mockResolvedValueOnce(current)
                .mockResolvedValueOnce(capabilities)
                .mockResolvedValueOnce(invalid)
                .mockResolvedValueOnce(recovered);
            const service = TestBed.inject(EditorService);
            await service.open('assets', 'scene.json');
            await expect(service.execute({type: 'undo'})).rejects.toMatchObject({kind: 'backend'});
            expect(service.snapshot()).toBe(recovered);
            expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
                'editor_open',
                'editor_capabilities',
                'editor_execute_incremental',
                'editor_snapshot',
            ]);
        },
    );

    it('queues scene switches before edits so the next request uses the new scene revision', async () => {
        const current: EditorSnapshot = {
            ...snapshot(7),
            project: {
                ...snapshot(7).project,
                scenes: [
                    {id: 'main', asset_path: 'scenes/main.json'},
                    {id: 'secondary', asset_path: 'scenes/secondary.json'},
                ],
            },
            scenes: [
                {id: 'main', asset_path: 'scenes/main.json', loaded: true, dirty: true},
                {id: 'secondary', asset_path: 'scenes/secondary.json', loaded: true, dirty: false},
            ],
            dirty: true,
        };
        const switched: EditorSnapshot = {...current, revision: 8, active_scene_id: 'secondary'};
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(commandUpdate(switched))
            .mockResolvedValueOnce(commandUpdate({...switched, revision: 9}));
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scenes/main.json');
        const switching = service.switchScene('secondary');
        const editing = service.execute({type: 'rename', key: 'actor', name: 'Changed secondary'});
        await Promise.all([switching, editing]);
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_execute_incremental', {
            request: {expected_revision: 7, command: {type: 'switch_scene', scene_id: 'secondary'}},
        });
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_execute_incremental', {
            request: {
                expected_revision: 8,
                command: {type: 'rename', key: 'actor', name: 'Changed secondary'},
            },
        });
        expect(service.snapshot()?.active_scene_id).toBe('secondary');
        expect(service.snapshot()?.scenes[0].dirty).toBe(true);
        expect(service.dirty()).toBe(true);
    });

    it('preserves the active scene and dirty drafts when a scene switch is rejected', async () => {
        const current: EditorSnapshot = {
            ...snapshot(3),
            dirty: true,
            scenes: [{id: 'main', asset_path: 'scenes/main.json', loaded: true, dirty: true}],
        };
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce(capabilities)
            .mockRejectedValueOnce('Scene is not registered in the catalog')
            .mockResolvedValueOnce(current);
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scenes/main.json');
        await expect(service.switchScene('missing')).rejects.toMatchObject({kind: 'backend'});
        expect(service.snapshot()).toEqual(current);
        expect(invoke).toHaveBeenLastCalledWith('editor_snapshot', undefined);
        expect(
            vi
                .mocked(invoke)
                .mock.calls.filter(([operation]) => operation === 'editor_execute_incremental'),
        ).toHaveLength(1);
        expect(vi.mocked(invoke).mock.calls.some(([operation]) => operation === 'editor_reload')).toBe(
            false,
        );
    });

    it('rejects commands before opening a document and browser-only use before invoking native IPC', async () => {
        const service = TestBed.inject(EditorService);
        await expect(service.execute({type: 'undo'})).rejects.toMatchObject({kind: 'not_open'});
        expect(invoke).not.toHaveBeenCalled();
        TestBed.resetTestingModule();
        vi.mocked(isTauri).mockReturnValue(false);
        const browser = TestBed.inject(EditorService);
        await expect(browser.open('assets', 'scene.json')).rejects.toMatchObject({
            kind: 'unavailable',
        });
        expect(invoke).not.toHaveBeenCalled();
    });

    it('restores the retained native workspace and its unsaved state after a frontend reload', async () => {
        const retained = {...snapshot(8), dirty: true, can_undo: true};
        vi.mocked(invoke).mockResolvedValueOnce(retained);
        const service = TestBed.inject(EditorService);
        expect(await service.restoreWorkspace()).toEqual(retained);
        expect(service.snapshot()).toEqual(retained);
        expect(service.workspaceGeneration()).toBe(1);
        expect(service.dirty()).toBe(true);
        expect(await service.restoreWorkspace()).toEqual(retained);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_snapshot', undefined);
    });

    it('treats a cold native launch as an empty workspace', async () => {
        vi.mocked(invoke).mockRejectedValueOnce('Open a scene before using the editor');
        const service = TestBed.inject(EditorService);
        expect(await service.restoreWorkspace()).toBeNull();
        expect(service.snapshot()).toBeNull();
        expect(service.workspaceGeneration()).toBe(0);
        expect(service.error()).toBeNull();
    });

    it('uses the project already opened by setup instead of fetching over it', async () => {
        const opened = snapshot(9);
        vi.mocked(invoke).mockResolvedValueOnce(opened);
        const service = TestBed.inject(EditorService);
        const open = service.openProject('new/project.json');
        const restore = service.restoreWorkspace();
        expect(await restore).toEqual(await open);
        expect(service.workspaceGeneration()).toBe(1);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_open_project', {
            manifestPath: 'new/project.json', expectedRevision: null, discardUnsaved: false,
        });
    });

    it('opens the selected project manifest and invalidates cached assets only after success', async () => {
        const opened: EditorSnapshot = {
            ...snapshot(8),
            active_scene_id: 'startup',
            scenes: [{id: 'startup', asset_path: 'scenes/startup.json', loaded: true, dirty: false}],
            project: {
                ...snapshot(8).project,
                startup_scene_id: 'startup',
                scenes: [{id: 'startup', asset_path: 'scenes/startup.json'}],
            },
        };
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockResolvedValueOnce([])
            .mockResolvedValueOnce(opened);
        const service = TestBed.inject(EditorService);
        await service.open('assets', 'scenes/main.json');
        await service.assets();
        expect(service.modelAssets()).toEqual([]);
        const manifest = 'D:/Projects/My Game/project.json';
        expect(await service.openProject(manifest)).toEqual(opened);
        expect(invoke).toHaveBeenLastCalledWith('editor_open_project', {
            manifestPath: manifest, expectedRevision: 3, discardUnsaved: false,
        });
        expect(service.snapshot()).toEqual(opened);
        expect(service.modelAssets()).toBeNull();
        expect(service.pending()).toBe(0);
    });

    it('preserves the current project and asset cache when opening another project fails', async () => {
        const current = {...snapshot(3), dirty: true};
        vi.mocked(invoke)
            .mockResolvedValueOnce(current)
            .mockResolvedValueOnce([])
            .mockRejectedValueOnce('Invalid project manifest')
            .mockResolvedValueOnce(snapshot(4));
        const service = TestBed.inject(EditorService);
        await service.openProject('current/project.json');
        await service.assets();
        await expect(service.openProject('invalid/project.json')).rejects.toMatchObject({
            kind: 'backend',
            operation: 'editor_open_project',
        });
        expect(service.snapshot()).toEqual(current);
        expect(service.modelAssets()).toEqual([]);
        expect(service.dirty()).toBe(true);
        await service.saveProject();
        expect(invoke).toHaveBeenLastCalledWith('editor_save_project', {expectedRevision: 3});
        expect(service.error()).toBeNull();
    });

    it('coalesces catalogue scans off the edit queue and ignores results from a replaced project', async () => {
        const oldScan = deferred<readonly ModelAsset[]>();
        const newScan = deferred<readonly ModelAsset[]>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockReturnValueOnce(oldScan.promise)
            .mockResolvedValueOnce(snapshot(4))
            .mockReturnValueOnce(newScan.promise);
        const service = TestBed.inject(EditorService);
        await service.openProject('old/project.json');
        const old = service.assets();
        expect(service.assets(true)).toBe(old);
        expect(service.busy()).toBe(false);
        await service.openProject('new/project.json');
        const current = service.assets();
        oldScan.resolve([{name: 'Old model', path: 'props/old.glb'}]);
        await old;
        expect(service.modelAssets()).toBeNull();
        expect(service.assets()).toBe(current);
        const models = [{name: 'New model', path: 'props/new.glb'}];
        newScan.resolve(models);
        expect(await current).toEqual(models);
        expect(service.modelAssets()).toEqual(models);
    });

    it('queues scene registration, save-as, project save and reload with each returned revision', async () => {
        for (const revision of [10, 11, 12, 13, 14]) {
            vi.mocked(invoke).mockResolvedValueOnce(snapshot(revision));
        }
        const service = TestBed.inject(EditorService);
        await service.openProject('game/project.json');
        const registering = service.registerScene('scenes/second.json');
        const savingAs = service.saveSceneAs('scenes/renamed.json');
        const savingProject = service.saveProject();
        const reloading = service.reload();
        expect(service.pending()).toBe(4);
        await Promise.all([registering, savingAs, savingProject, reloading]);
        expect(vi.mocked(invoke).mock.calls.slice(1)).toEqual([
            ['editor_register_scene', {path: 'scenes/second.json', expectedRevision: 10}],
            ['editor_save_scene_as', {path: 'scenes/renamed.json', expectedRevision: 11}],
            ['editor_save_project', {expectedRevision: 12}],
            ['editor_reload', {policy: 'discard_unsaved', expectedRevision: 13}],
        ]);
        expect(service.snapshot()?.revision).toBe(14);
        expect(service.pending()).toBe(0);
    });

    it('uses the recovered revision for a queued project save after save-as conflicts', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(3))
            .mockRejectedValueOnce('Revision conflict: current 9')
            .mockResolvedValueOnce(snapshot(9))
            .mockResolvedValueOnce(snapshot(10));
        const service = TestBed.inject(EditorService);
        await service.openProject('game/project.json');
        const savingAs = service.saveSceneAs('scenes/renamed.json');
        const savingProject = service.saveProject();
        await expect(savingAs).rejects.toMatchObject({kind: 'conflict'});
        await savingProject;
        expect(invoke).toHaveBeenNthCalledWith(2, 'editor_save_scene_as', {
            path: 'scenes/renamed.json',
            expectedRevision: 3,
        });
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_snapshot', undefined);
        expect(invoke).toHaveBeenLastCalledWith('editor_save_project', {expectedRevision: 9});
        expect(
            vi.mocked(invoke).mock.calls.filter(([operation]) => operation === 'editor_save_scene_as'),
        ).toHaveLength(1);
        expect(service.snapshot()?.revision).toBe(10);
    });

    it('rejects scene lifecycle persistence calls before a project is open without invoking IPC', async () => {
        const service = TestBed.inject(EditorService);
        await expect(service.registerScene('scenes/second.json')).rejects.toMatchObject({
            kind: 'not_open',
        });
        await expect(service.saveSceneAs('scenes/renamed.json')).rejects.toMatchObject({
            kind: 'not_open',
        });
        await expect(service.saveProject()).rejects.toMatchObject({kind: 'not_open'});
        expect(invoke).not.toHaveBeenCalled();
        expect(service.pending()).toBe(0);
    });

    it('deduplicates capabilities and rejects incompatible protocol/schema before caching', async () => {
        const result = deferred<EditorCapabilities>();
        vi.mocked(invoke).mockReturnValueOnce(result.promise);
        const service = TestBed.inject(EditorService);
        const first = service.loadCapabilities();
        const second = service.loadCapabilities();
        expect(second).toBe(first);
        result.resolve({...capabilities, protocol_version: 1});
        await expect(first).rejects.toMatchObject({kind: 'backend'});
        expect(service.capabilities()).toBeNull();
        vi.mocked(invoke).mockResolvedValueOnce({...capabilities, scene_schema_version: 2});
        await expect(service.loadCapabilities()).rejects.toMatchObject({kind: 'backend'});
        expect(service.capabilities()).toBeNull();
        vi.mocked(invoke).mockResolvedValueOnce(capabilities);
        expect(await service.loadCapabilities()).toEqual(capabilities);
        await service.loadCapabilities();
        expect(invoke).toHaveBeenCalledTimes(3);
    });

    it('caches module metadata for alternate modules and accepts older hosts without metadata', async () => {
        const service = TestBed.inject(EditorService);
        const advertised = {...capabilities, gameplay_modules: [gameplayModule]};
        vi.mocked(invoke).mockResolvedValueOnce(advertised);
        expect(await service.loadCapabilities()).toEqual(advertised);
        expect(service.capabilities()?.gameplay_modules?.[0].scene_roles['finish']).toEqual([]);
        await service.loadCapabilities();
        expect(invoke).toHaveBeenCalledTimes(1);
    });

    it.each([
        ['null catalog', null],
        ['object catalog', {}],
        ['empty module ID', [{...gameplayModule, id: ''}]],
        ['invalid module ID', [{...gameplayModule, id: 'Uppercase'}]],
        ['long module ID', [{...gameplayModule, id: 'a'.repeat(33)}]],
        ['duplicate module IDs', [gameplayModule, gameplayModule]],
        ['empty label', [{...gameplayModule, label: '  '}]],
        ['missing description', [{...gameplayModule, description: undefined}]],
        ['invalid role collection', [{...gameplayModule, default_roles: {}}]],
        ['empty role name', [{...gameplayModule, default_roles: [{...gameplayModule.default_roles[0], name: ''}]}]],
        ['long UTF-8 role name', [{...gameplayModule, default_roles: [{...gameplayModule.default_roles[0], name: 'é'.repeat(513)}]}]],
        ['role control character', [{...gameplayModule, default_roles: [{...gameplayModule.default_roles[0], name: 'bad\nrole'}]}]],
        ['missing role hint', [{...gameplayModule, default_roles: [{name: 'goal', label: 'Goal'}]}]],
        ['duplicate roles', [{...gameplayModule, default_roles: [...gameplayModule.default_roles, ...gameplayModule.default_roles]}]],
        ['invalid scene overrides', [{...gameplayModule, scene_roles: []}]],
        ['invalid scene ID', [{...gameplayModule, scene_roles: {'two scenes': []}}]],
        ['long scene ID', [{...gameplayModule, scene_roles: {['x'.repeat(257)]: []}}]],
        ['malformed scene roles', [{...gameplayModule, scene_roles: {finish: null}}]],
    ])('rejects malformed %s before caching gameplay metadata', async (_label, modules) => {
        const service = TestBed.inject(EditorService);
        vi.mocked(invoke).mockResolvedValueOnce({...capabilities, gameplay_modules: modules});
        await expect(service.loadCapabilities()).rejects.toThrow('invalid gameplay module metadata');
        expect(service.capabilities()).toBeNull();
        vi.mocked(invoke).mockResolvedValueOnce(capabilities);
        await service.loadCapabilities();
        expect(service.capabilities()?.gameplay_modules).toBeUndefined();
    });

    it('accepts an asset operation snapshot and retains the displayed catalog until refresh', async () => {
        const asset = {name: 'Imported', path: 'models/imported.glb', kind: 'model' as const,
            asset_id: 'imported-id', fingerprint: 'new-fingerprint'};
        const previous = [{name: 'Old model', path: 'models/old.glb'}];
        const next = snapshot(2);
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce(previous)
            .mockResolvedValueOnce({operation_id: 'import-operation', asset, snapshot: next});
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.assets();
        const result = await service.importExternalGlb('C:/Models/source.glb', 'models/imported.glb', {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19, revision: 1});
        expect(result.asset).toEqual(asset);
        expect(service.snapshot()).toBe(next);
        expect(service.modelAssets()).toEqual(previous);
        expect(invoke).toHaveBeenLastCalledWith('editor_import_external_glb', {
            sourcePath: 'C:/Models/source.glb', destinationPath: 'models/imported.glb', expectedGeneration: 19, expectedRevision: 1,
        });
        vi.mocked(invoke).mockResolvedValueOnce([asset]);
        expect(await service.assets()).toEqual([asset]);
        expect(service.modelAssets()).toEqual([asset]);
    });

    it('reviews only native-selected pack files and publishes through the approved token and exact scope', async () => {
        const asset = {name: 'Arch', path: 'props/ruins_arch.glb', kind: 'model' as const};
        const review = {review_id: 'approved', files: [{source_name: 'arch.glb', destination_path: asset.path,
            bytes: 4712, mesh_count: 1, error: null}]};
        const next = snapshot(2);
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce(['arch.glb'])
            .mockResolvedValueOnce(review)
            .mockResolvedValueOnce({operation_id: 'pack-import', assets: [asset], snapshot: next});
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const scope = {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19, revision: 1};
        expect(await service.chooseExternalGlbPack(scope)).toEqual(['arch.glb']);
        expect(invoke).toHaveBeenLastCalledWith('editor_choose_external_glb_pack', {expectedGeneration: 19});
        const preset = {destination_folder: 'props', name_prefix: 'ruins_'};
        const reviewed = await service.reviewExternalGlbPack(preset, scope);
        expect(reviewed).toEqual(review);
        expect(invoke).toHaveBeenLastCalledWith('editor_review_external_glb_pack', {preset, expectedGeneration: 19, expectedRevision: 1});

        const imported = await service.importExternalGlbPack(reviewed.review_id!, scope);
        expect(imported.assets).toEqual([asset]);
        expect(service.snapshot()).toBe(next);
        expect(invoke).toHaveBeenLastCalledWith('editor_import_external_glb_pack', {
            reviewId: 'approved', expectedGeneration: 19, expectedRevision: 1,
        });
    });

    it('retains newer workspace state while returning individual batch reimport results', async () => {
        const newer = snapshot(7);
        const reviewed = {review_id: 'reimports', files: [
            {source_name: 'column.glb', destination_path: 'props/column.glb', error: null},
            {source_name: 'arch.glb', destination_path: 'props/arch.glb', error: null},
        ]};
        const result = {snapshot: snapshot(6), retry_id: 'retry', results: [
            {asset_id: 'column', path: 'props/column.glb', status: 'reimported', error: null},
            {asset_id: 'arch', path: 'props/arch.glb', status: 'failed', error: 'Scene changed'},
        ]};
        vi.mocked(invoke).mockResolvedValueOnce(newer).mockResolvedValueOnce(reviewed).mockResolvedValueOnce(result);
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const scope = {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19, revision: 7};
        expect(await service.reviewGlbReimports(scope)).toEqual(reviewed);
        expect(invoke).toHaveBeenLastCalledWith('editor_review_glb_reimports', {expectedGeneration: 19, expectedRevision: 7});
        expect(await service.applyGlbReimports('reimports', scope)).toEqual(result);
        expect(invoke).toHaveBeenLastCalledWith('editor_apply_glb_reimports', {
            reviewId: 'reimports', expectedGeneration: 19, expectedRevision: 7,
        });
        expect(service.snapshot()).toBe(newer);

        vi.mocked(invoke).mockResolvedValueOnce({...reviewed, files: [reviewed.files[1]]});
        const retry = await service.reviewGlbReimports(scope, result.retry_id);
        expect(retry.files).toHaveLength(1);
        expect(invoke).toHaveBeenLastCalledWith('editor_review_glb_reimports', {
            expectedGeneration: 19, expectedRevision: 7, retryId: 'retry',
        });
        vi.mocked(invoke).mockRejectedValueOnce(new Error('Asset operation belongs to a different open project'));
        await expect(service.applyGlbReimports('second-token', scope)).rejects.toThrow('different open project');
        expect(invoke).toHaveBeenLastCalledWith('editor_apply_glb_reimports', {
            reviewId: 'second-token', expectedGeneration: 19, expectedRevision: 7,
        });
        expect(service.snapshot()).toBe(newer);
    });

    it('places a published primitive with its current revision and the exact workspace and scene', async () => {
        const asset = {name: 'Plane', path: 'models/primitives/v1/plane.glb', asset_id: 'plane-id', kind: 'model'};
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce({operation_id: 'primitive', asset, snapshot: snapshot(2)})
            .mockResolvedValueOnce(snapshot(3));
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const workspaceGeneration = service.workspaceGeneration();
        const shape = await service.ensurePrimitive('plane', {workspaceGeneration, nativeGeneration: 17, revision: 1});
        expect(invoke).toHaveBeenLastCalledWith('editor_ensure_primitive', {
            kind: 'plane', expectedGeneration: 17, expectedRevision: 1,
        });
        await service.importModel(shape.asset.path, [0, 0, 0], workspaceGeneration, shape.snapshot.revision, {
            nativeGeneration: 17, sceneId: shape.snapshot.active_scene_id,
        });
        expect(invoke).toHaveBeenLastCalledWith('editor_import_model', {
            path: asset.path, position: [0, 0, 0], expectedRevision: 2,
            expectedGeneration: 17, expectedScene: shape.snapshot.active_scene_id,
        });
        expect(service.snapshot()?.revision).toBe(3);
    });

    it('ignores a pre-publication catalog reply and requests fresh entries after a move', async () => {
        const original: ModelAsset = {name: 'Actor', path: 'actor.glb', asset_id: 'actor-id'};
        const moved = {...original, path: 'moved.glb'};
        const stale = deferred<readonly ModelAsset[]>();
        const fresh = deferred<readonly ModelAsset[]>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce([original])
            .mockReturnValueOnce(stale.promise)
            .mockResolvedValueOnce({operation_id: 'move', asset: moved, snapshot: snapshot(2)})
            .mockReturnValueOnce(fresh.promise);
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.assets();
        const oldRequest = service.assets(true);
        await service.moveAsset('actor-id', 'moved.glb', {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19, revision: 1});
        const newRequest = service.assets();
        expect(newRequest).not.toBe(oldRequest);
        expect(service.modelAssets()).toEqual([original]);
        fresh.resolve([moved]);
        await newRequest;
        stale.resolve([original]);
        await oldRequest;
        expect(service.modelAssets()).toEqual([moved]);
        expect(vi.mocked(invoke).mock.calls.filter(([name]) => name === 'editor_assets')).toHaveLength(3);
    });

    it('carries reimport fingerprint and captured revision without rewriting the request', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(5))
            .mockResolvedValueOnce({operation_id: 'reimport', asset: {name: 'Actor', path: 'actor.glb'}, snapshot: snapshot(6)});
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.reimportAsset('actor-id', 'captured-fingerprint', 'C:/Models/new.glb', {workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19, revision: 4});
        expect(invoke).toHaveBeenLastCalledWith('editor_reimport_asset', {
            assetId: 'actor-id', expectedFingerprint: 'captured-fingerprint', sourcePath: 'C:/Models/new.glb', expectedGeneration: 19, expectedRevision: 4,
        });
    });

    it('accepts orbit cameras through a full snapshot and a camera-only delta', async () => {
        const start = snapshot(1);
        const orbit = {
            target: 'actor', pivot_offset: [0, 0.7, 0] as const, initial_yaw: 0, initial_pitch: -0.3,
            initial_distance: 5, min_distance: 1, max_distance: 8, min_pitch: -1, max_pitch: 1,
            follow_seconds: 0.1, recovery_seconds: 0.2, teleport_distance: 8,
            probe_radius: 0.25, obstruction_mask: 1,
        };
        const original = {
            ...start,
            document: {...start.document, entities: [entity('actor')]}
        };
        const camera = {...original.document.camera, orbit};
        const authored = {...original, revision: 2, scene_revision: 2, document: {...original.document, camera}};
        const tuned = {...camera, orbit: {...orbit, initial_distance: 6}};
        const next = {...authored, revision: 3, scene_revision: 3};
        vi.mocked(invoke).mockResolvedValueOnce(original)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(commandUpdate(authored))
            .mockResolvedValueOnce(delta(next, [], tuned));
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.execute({type: 'set_camera', camera});
        expect(service.document()?.camera.orbit).toEqual(orbit);
        await service.execute({type: 'set_camera', camera: tuned});
        expect(service.document()?.camera).toEqual(tuned);
    });

    it('accepts component metadata and carries its per-entity views through deltas', async () => {
        const component = {id: 'mesh', schema_version: 1 as const, enabled: true,
            data: {kind: 'mesh_renderer' as const, model_path: 'actor.glb', asset_id: null, mesh_index: null, material: null}};
        const original = {...snapshot(1), document: {...snapshot(1).document,
            entities: [{...entity('actor'), component_views: [component]}]}};
        const next = {...original, revision: 2, scene_revision: 2, document: {...original.document,
            entities: [{...original.document.entities[0], renderable: false, component_views: [{...component, enabled: false}]}]}};
        vi.mocked(invoke).mockResolvedValueOnce(original).mockResolvedValueOnce({...capabilities,
            component_types: [{type_id: 'engine.mesh_renderer', kind: 'mesh_renderer', label: 'Mesh Renderer', description: 'Shared model', max_per_object: 1}]})
            .mockResolvedValueOnce(delta(next, next.document.entities));
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.execute({type: 'set_component_enabled', key: 'actor', component_id: 'mesh', enabled: false});
        expect(service.document()?.schema_version).toBe(1);
        expect(service.document()?.entities[0].component_views?.[0].enabled).toBe(false);
        expect(service.document()?.entities[0].renderable).toBe(false);
    });

    it('uses native playtest scope and refreshes the authored snapshot only after a replay starts or is canceled', async () => {
        const authored = snapshot(7);
        const playing: EditorSnapshot = {...authored, mode: 'play', revision: 8, play_session_id: 'replay'};
        const stopped = {...authored, revision: 9};
        const summary: PlaytestRouteSummary = {
            identity: {entry_scene_id: 'main', entry_scene_path: 'scenes/main.json', fixed_hz: 60, playable_fingerprint: 'ab'.repeat(32)},
            end: 'complete', elapsed_ticks: 1, sampled_ticks: 0, idle_ticks: 0, position_samples: 0,
            scenes: [{scene_id: 'main', scene_generation: 0, entry_tick: 0}], checkpoints: [],
        };
        const comparison = {baseline: summary, revised: summary, same_identity: true, same_checkpoint_order: true,
            elapsed_seconds_delta: 0, idle_seconds_delta: 0};
        vi.mocked(invoke).mockResolvedValueOnce(authored).mockResolvedValueOnce(null)
            .mockResolvedValueOnce({recording: 'armed', replaying: false}).mockResolvedValueOnce(summary)
            .mockResolvedValueOnce(comparison).mockResolvedValueOnce(null).mockResolvedValueOnce(true)
            .mockResolvedValueOnce(playing).mockResolvedValueOnce(null).mockResolvedValueOnce(stopped);
        const editor = TestBed.inject(EditorService);
        await editor.openProject('project.json');
        const scope = {workspaceGeneration: editor.workspaceGeneration(), nativeGeneration: 19, revision: 7};
        await editor.armPlaytest(scope);
        expect(await editor.playtestStatus(scope)).toEqual({recording: 'armed', replaying: false});
        expect(await editor.exportPlaytest(scope)).toEqual(summary);
        expect(await editor.comparePlaytests(scope)).toEqual(comparison);
        expect(await editor.openPlaytestReplay(scope)).toBe(false);
        expect(editor.snapshot()).toBe(authored);
        expect(await editor.openPlaytestReplay(scope)).toBe(true);
        expect(editor.snapshot()).toBe(playing);
        await editor.cancelPlaytest({...scope, revision: 8});
        expect(editor.snapshot()).toBe(stopped);
        expect(invoke).toHaveBeenNthCalledWith(2, 'editor_playtest_arm', {expectedGeneration: 19, expectedRevision: 7});
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_playtest_status', {expectedGeneration: 19});
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_playtest_export', {expectedGeneration: 19});
        expect(invoke).toHaveBeenNthCalledWith(5, 'editor_playtest_compare', {expectedGeneration: 19});
        expect(invoke).toHaveBeenNthCalledWith(6, 'editor_playtest_open_replay', {expectedGeneration: 19, expectedRevision: 7});
        expect(invoke).toHaveBeenNthCalledWith(8, 'editor_snapshot', undefined);
        expect(invoke).toHaveBeenNthCalledWith(9, 'editor_playtest_cancel', {expectedGeneration: 19});
        expect(invoke).toHaveBeenNthCalledWith(10, 'editor_snapshot', undefined);
        await expect(editor.playtestStatus({...scope, workspaceGeneration: scope.workspaceGeneration + 1}))
            .rejects.toThrow('The workspace changed');
        expect(invoke).toHaveBeenCalledTimes(10);
    });

    it('serializes scoped environment preview and restore without publishing an authored snapshot', async () => {
        const editor = TestBed.inject(EditorService);
        const pending = deferred<unknown>();
        const scene = snapshot(6);
        vi.mocked(invoke).mockResolvedValueOnce(scene).mockReturnValueOnce(pending.promise).mockResolvedValueOnce(null);
        await editor.openProject('project.json');
        const generation = editor.workspaceGeneration();
        const scope = {scene_id: 'main', expected_generation: 7, expected_revision: 6};
        const values: EnvironmentValues = {sun_direction: [0, -1, 0], sun_color: [1, 1, 1], sun_intensity: 1,
            sky_zenith: [0, 0.1, 0.2], sky_horizon: [0.1, 0.2, 0.3], sky_exposure_ev: 0, ambient_linear: [0.2, 0.2, 0.2],
            fog_density: 0.1, wet_intensity: 1, precipitation_scale: 0.8};
        const sample = {profile_id: 'weather', phase_ticks: 10, values, sun: null, precipitation: null};
        const preview = editor.previewEnvironment({...scope, phase_ticks: 10}, generation);
        const restore = editor.previewEnvironment({...scope, phase_ticks: null}, generation);
        await vi.waitFor(() => expect(invoke).toHaveBeenCalledTimes(2));
        expect(invoke).toHaveBeenNthCalledWith(2, 'editor_preview_environment', {request: {...scope, phase_ticks: 10}});
        pending.resolve(sample);
        expect(await preview).toEqual(sample);
        expect(await restore).toBeNull();
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_preview_environment', {request: {...scope, phase_ticks: null}});
        expect(editor.snapshot()).toBe(scene);
        vi.mocked(invoke).mockResolvedValueOnce({...sample, phase_ticks: 11});
        await expect(editor.previewEnvironment({...scope, phase_ticks: 10}, generation)).rejects.toThrow('invalid environment preview');
        await expect(editor.previewEnvironment({...scope, phase_ticks: null}, generation + 1)).rejects.toThrow('The workspace changed');
        expect(invoke).toHaveBeenCalledTimes(4);
    });

    it('accepts new project environment profiles only when their scene references exist', () => {
        const before = snapshot(1);
        const after = snapshot(2);
        const values: EnvironmentValues = {sun_direction: [0, -1, 0], sun_color: [1, 1, 1], sun_intensity: 3,
            sky_zenith: [0.1, 0.2, 0.3], sky_horizon: [0.3, 0.2, 0.1], sky_exposure_ev: 0, ambient_linear: [0, 0, 0],
            fog_density: 0, precipitation_scale: 0, wet_intensity: 0};
        const profile = {id: 'rain', schema_version: 1, duration_ticks: 8, start_phase_ticks: 0,
            members: [{scene_id: 'main'}], keyframes: [{tick: 0, values}]};
        const publication = (environment: unknown) => ({kind: 'snapshot', receipt: receipt(after),
            snapshot: {...after, project: {...after.project, environment}}});
        expect(applyEditorUpdate(before, commandUpdate(after)).project.environment).toBeUndefined();
        expect(applyEditorUpdate(before, publication({profiles: [profile]})).project.environment).toEqual({profiles: [profile]});
        expect(() => applyEditorUpdate(before, publication({profiles: [{...profile, members: [{scene_id: 'unknown'}]}]})))
            .toThrow('inconsistent');
    });

    it('scopes a probe bake and its concurrent cancel and only invalidates the asset catalog on a valid result', async () => {
        const opened = snapshot(7);
        const bake = deferred<unknown>();
        const id = '11111111-1111-4111-8111-111111111111';
        const result = {asset_id: id, samples: 64};
        vi.mocked(invoke).mockResolvedValueOnce(opened).mockResolvedValueOnce([]).mockReturnValueOnce(bake.promise)
            .mockResolvedValueOnce(true).mockResolvedValueOnce([{kind: 'probe_grid', path: 'lighting/probes.probe-grid',
                name: 'Probe Grid', asset_id: id}]).mockResolvedValueOnce({...result, samples: 63}).mockResolvedValueOnce({});
        const editor = TestBed.inject(EditorService);
        await editor.openProject('project.json');
        await editor.assets();
        const generation = editor.workspaceGeneration();
        const scope: ProbeGridBakeScope = {scene_id: 'main', expected_generation: 15, expected_revision: 7,
            request_id: '22222222-2222-4222-8222-222222222222'};
        const request = {...scope, min: [-5, 0, -5], max: [5, 5, 5], dimensions: [4, 4, 4]} as const;
        const pending = editor.bakeProbeGrid(request, generation);
        expect(await editor.cancelProbeGrid(scope, generation)).toBe(true);
        expect(invoke).toHaveBeenNthCalledWith(3, 'editor_bake_probe_grid', {request});
        expect(invoke).toHaveBeenNthCalledWith(4, 'editor_cancel_probe_grid', {request: scope});
        expect(editor.catalogueFiles()).toEqual([]);

        bake.resolve(result);
        expect(await pending).toEqual(result);
        expect(editor.snapshot()).toBe(opened);
        await editor.assets();
        expect(editor.catalogueFiles().map(file => file.asset_id)).toEqual([id]);
        await expect(editor.bakeProbeGrid(request, generation)).rejects.toThrow('invalid probe-grid bake result');
        await expect(editor.cancelProbeGrid(scope, generation)).rejects.toThrow('invalid probe-grid cancellation');
        await expect(editor.cancelProbeGrid(scope, generation + 1)).rejects.toThrow('The workspace changed');
        await editor.assets();
        expect(invoke).toHaveBeenCalledTimes(7);
    });

    it('validates Spot settings, scene exposure and the local shadow entity in incremental snapshots', () => {
        const settings = {kind: 'spot', color: [1, 0.8, 0.7], intensity: 2, range: 20,
            spot: {inner_degrees: 0, outer_degrees: 35}};
        const view = {id: 'light', enabled: true, settings};
        const exposure = {mode: 'adaptive', compensation_ev: 0, min_ev: -8, max_ev: 8, brighten_seconds: 0.05, darken_seconds: 10};
        const lighting = {local_shadow_light: 'lamp', exposure};
        const read = (environment: unknown, attachment: unknown = view, projected: unknown = settings) => {
            const next = snapshot(2);
            return applyEditorUpdate(snapshot(1), {kind: 'snapshot', receipt: receipt(next),
                snapshot: {...next, document: {...next.document, environment,
                    entities: [{...entity('lamp'), light: attachment}],
                    lights: [{key: 'lamp', name: 'Lamp', position: [0, 0, 0], direction: [0, -1, 0], ...projected as object}],
                }},
            }).document;
        };
        expect(read({lighting}).environment).toEqual({lighting});
        expect(read({}, {...view, settings: {...settings, kind: 'point', spot: undefined}},
            {...settings, kind: 'point', spot: undefined}).environment).toEqual({});
        expect(() => read({lighting}, {...view, enabled: false})).toThrow('inconsistent');
        expect(() => read({lighting: {...lighting, local_shadow_light: 'missing'}})).toThrow('inconsistent');
        expect(() => read({lighting: {...lighting, probe_grid: '../raw.probe-grid'}})).toThrow('inconsistent');
        expect(() => read({lighting: {...lighting, exposure: {...exposure, min_ev: 7, max_ev: -7}}})).toThrow('inconsistent');
        expect(() => read({lighting: {...lighting, exposure: {...exposure, brighten_seconds: 0.01}}})).toThrow('inconsistent');
        for (const spot of [null, {inner_degrees: 40, outer_degrees: 35}, {inner_degrees: 0, outer_degrees: 90},
            {inner_degrees: 0, outer_degrees: 35, unknown: true}]) {
            expect(() => read({}, {...view, settings: {...settings, spot}})).toThrow('inconsistent');
            expect(() => read({}, view, {...settings, spot})).toThrow('inconsistent');
        }
    });

    it('validates PBR in both material views of an incremental snapshot', () => {
        const color = {base_color_factor: [1, 1, 1, 1] as const};
        const layer = {mask_asset_id: '11111111-1111-4111-8111-111111111111', base_color_linear: [0, 1, 0.5],
            metallic: 0, roughness: 1, strength: 0};
        const material = {...color, pbr: {metallic: null, roughness: 0, weathering: layer}};
        const renderable = entity('stone');
        const read = (entityMaterial: unknown, componentMaterial: unknown) => {
            const view = {id: 'mesh', schema_version: 1, enabled: true,
                data: {kind: 'mesh_renderer', model_path: 'stone.glb', material: componentMaterial}};
            const next = snapshot(2);
            return applyEditorUpdate(snapshot(1), {kind: 'snapshot', receipt: receipt(next),
                snapshot: {...next, document: {...next.document,
                    entities: [{...renderable, material: entityMaterial, component_views: [view]}],
                }},
            }).document.entities[0];
        };
        expect(read(material, material).material).toEqual(material);
        expect(read(color, {...color, pbr: null}).material).toEqual(color);
        for (const pbr of [{metallic: -1}, {roughness: Infinity}, {unknown: true},
            {weathering: {...layer, mask_asset_id: '../textures/mask.png'}},
            {weathering: {...layer, base_color_linear: [1, NaN, 1]}},
            {weathering: {...layer, strength: 1.01}}, {weathering: {...layer, unknown: true}},
        ]) {
            const invalid = {...color, pbr};
            expect(() => read(material, invalid)).toThrow('inconsistent');
            expect(() => read(invalid, material)).toThrow('inconsistent');
        }
    });

    it('reads Terrain Tile capabilities and accepts a single compatible tile view', async () => {
        const type: ComponentTypeDescriptor = {kind: 'terrain_tile', type_id: 'engine.terrain_tile', label: 'Terrain Tile',
            description: 'Terrain revision and collision settings.', max_per_object: 1};
        vi.mocked(invoke).mockResolvedValueOnce({...capabilities, component_types: [type]});
        const service = TestBed.inject(EditorService);
        expect((await service.loadCapabilities()).component_types).toEqual([type]);

        const settings = {asset_id: '11111111-1111-4111-8111-111111111111', max_walkable_slope_degrees: 38};
        const tile: TerrainTileAttachment = {id: 'hill', enabled: true, settings: {
            ...settings, interaction: {sensor: false, layers: 7, mask: 0xffff_ffff},
        }};
        const view: ComponentRecord = {id: tile.id, enabled: tile.enabled, schema_version: 1,
            data: {kind: 'terrain_tile', settings: tile.settings}};
        const next = snapshot(2);
        const hill = {...entity('hill'), renderable: false, terrain_tile: tile, component_views: [view]};
        const replace = (entities: readonly unknown[]) => ({kind: 'snapshot', receipt: receipt(next),
            snapshot: {...next, document: {...next.document, entities}}});
        expect(applyEditorUpdate(snapshot(1), replace([hill])).document.entities).toEqual([hill]);
        expect(applyEditorUpdate(snapshot(1), replace([{...hill, terrain_tile: {...tile, settings}}]))
            .document.entities[0].terrain_tile?.settings).toEqual(settings);
        expect(() => applyEditorUpdate(snapshot(1), replace([{...hill, component_views: [view, {...view, id: 'duplicate'}]}])))
            .toThrow('inconsistent');
        for (const invalid of [
            {...settings, asset_id: '00000000-0000-0000-0000-000000000000'},
            {...settings, max_walkable_slope_degrees: 90},
            {...settings, interaction: {sensor: false}},
            {...settings, interaction: {sensor: true, layers: 7, mask: 0xffff_ffff}},
        ]) {
            expect(() => applyEditorUpdate(snapshot(1), replace([{...hill, terrain_tile: {...tile, settings: invalid}}])))
                .toThrow('inconsistent');
        }
    });

    it('decodes a standalone Water Surface with its authored catalog reference', async () => {
        const type: ComponentTypeDescriptor = {kind: 'water_surface', type_id: 'engine.water_surface', label: 'Water Surface',
            description: 'Authored water recipe.', max_per_object: 1};
        vi.mocked(invoke).mockResolvedValueOnce({...capabilities, component_types: [type]});
        const service = TestBed.inject(EditorService);
        expect((await service.loadCapabilities()).component_types).toEqual([type]);

        const attachment = {id: 'lake-surface', enabled: true, settings: {asset_id: '11111111-1111-4111-8111-111111111111'}};
        const view: ComponentRecord = {id: attachment.id, enabled: true, schema_version: 1,
            data: {kind: 'water_surface', settings: attachment.settings}};
        const lake: SceneEntity = {...entity('lake'), renderable: false, water_surface: attachment, component_views: [view]};
        const next = snapshot(2);
        const read = (surface: SceneEntity) => applyEditorUpdate(snapshot(1), commandUpdate({...next,
            document: {...next.document, entities: [surface]},
        }));
        expect(read(lake).document.entities[0].water_surface).toEqual(attachment);
        expect(() => read({...lake, water_surface: {...attachment, settings: {asset_id: '../river.water.json'}}})).toThrow('inconsistent');
        expect(() => read({...lake, component_views: [view, {...view, id: 'duplicate'}]})).toThrow('inconsistent');
    });

    it('adopts a source-save snapshot while preserving catalog selection until a fresh query', async () => {
        const prefab = {schema_version: 1 as const, gameplay: null, reference_slots: {}, entities: [{key: 'source', name: 'Source',
            transform: {position: [0, 0, 0] as const, rotation: [0, 0, 0] as const, scale: [1, 1, 1] as const}, components: []}]};
        const draft = {draft_id: 'draft', workspace_generation: 101, revision: 1, path: 'source.json', asset_id: 'source-id', fingerprint: 'updated', prefab};
        const old = [{name: 'Source', path: 'source.json', kind: 'prefab', asset_id: 'source-id', fingerprint: 'old'}];
        const current = snapshot(1);
        vi.mocked(invoke).mockResolvedValueOnce(current).mockResolvedValueOnce(old)
            .mockResolvedValueOnce({draft, snapshot: current}).mockResolvedValueOnce([{...old[0], fingerprint: 'updated'}]);
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json'); await service.assets();
        await service.savePrefabSource('draft', prefab, service.workspaceGeneration(), 1);
        expect(invoke).toHaveBeenLastCalledWith('editor_prefab_source_save', {draftId: 'draft', prefab, expectedRevision: 1});
        expect(service.snapshot()).toBe(current);
        expect(service.modelAssets()).toEqual(old);
        expect((await service.assets())[0].fingerprint).toBe('updated');
    });

    it('carries reviewed prefab draft tokens and revisions through link and update publication', async () => {
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(5))
            .mockResolvedValueOnce(snapshot(6)).mockResolvedValueOnce(snapshot(7));
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const generation = service.workspaceGeneration();
        await service.instantiateLinkedPrefab('source.json', 'reviewed-link', [0, 0, 0], {Actor: 'player'}, generation, 4);
        expect(invoke).toHaveBeenLastCalledWith('editor_instantiate_linked_prefab', {
            path: 'source.json', draftId: 'reviewed-link', position: [0, 0, 0], bindings: {Actor: 'player'}, expectedRevision: 4,
        });
        await service.updateLinkedPrefab('anchor', 'reviewed-update', 'keep_local', {Actor: 'player'}, generation, 5);
        expect(invoke).toHaveBeenLastCalledWith('editor_update_linked_prefab', {
            rootKey: 'anchor', draftId: 'reviewed-update', resolution: 'keep_local', bindings: {Actor: 'player'}, expectedRevision: 5,
        });
        expect(service.snapshot()?.revision).toBe(7);
    });

    it('queries bounded runtime state without requesting an authored snapshot or changing global feedback', async () => {
        const page = {play_session_id: 'play', run_id: 'run', scene_id: 'main', tick: 0, topology_revision: 0,
            total_entities: 0, entities: [], timer_count: 0, pending_spawns: 0, last_error: null};
        vi.mocked(invoke).mockResolvedValueOnce(page);
        const service = TestBed.inject(EditorService);
        expect(await service.inspectRuntime(32, 32)).toEqual(page);
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_runtime_inspect', {offset: 32, limit: 32});
        await expect(service.inspectRuntime(0, 129)).rejects.toThrow('1–128');
        expect(invoke).toHaveBeenCalledTimes(1);
        expect(service.error()).toBeNull();
    });

    it('rejects queued asset publication when its workspace was replaced', async () => {
        const replacement = deferred<EditorSnapshot>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockReturnValueOnce(replacement.promise);
        const service = TestBed.inject(EditorService);
        await service.openProject('first/project.json');
        const generation = service.workspaceGeneration();
        const reopen = service.openProject('second/project.json');
        const stale = service.importExternalGlb('C:/Models/old.glb', 'old.glb', {workspaceGeneration: generation, nativeGeneration: 19, revision: 1});
        const rejected = expect(stale).rejects.toThrow('workspace changed');
        replacement.resolve(snapshot(10));
        await reopen;
        await rejected;
        expect(vi.mocked(invoke).mock.calls.some(([name]) => name === 'editor_import_external_glb')).toBe(false);
        expect(vi.mocked(invoke).mock.calls.some(([name]) => name === 'editor_snapshot')).toBe(false);
        expect(service.snapshot()?.revision).toBe(10);
        expect(service.error()).toBeNull();
    });

    it('does not replace current workspace feedback with a late source-picker rejection', async () => {
        const picker = deferred<string | null>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockReturnValueOnce(picker.promise)
            .mockResolvedValueOnce(snapshot(10))
            .mockRejectedValueOnce('Current workspace picker failure');
        const service = TestBed.inject(EditorService);
        await service.openProject('first/project.json');
        const stale = service.chooseExternalGlb({workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 19});
        expect(invoke).toHaveBeenLastCalledWith('editor_choose_external_glb', {expectedGeneration: 19});
        const rejected = expect(stale).rejects.toThrow('Old workspace picker failure');
        await service.openProject('second/project.json');
        await expect(service.chooseExternalGlb({workspaceGeneration: service.workspaceGeneration(), nativeGeneration: 20})).rejects.toThrow('Current workspace picker failure');
        const currentError = service.error();
        picker.reject('Old workspace picker failure');
        await rejected;
        expect(service.error()).toBe(currentError);
        expect(service.snapshot()?.revision).toBe(10);
    });

    it('coalesces queued viewport bounds to the latest geometry', async () => {
        vi.mocked(invoke).mockResolvedValue(status);
        const service = TestBed.inject(EditorService);
        const first = service.updateViewportBounds(bounds);
        const second = service.updateViewportBounds({...bounds, x: 10});
        const third = service.updateViewportBounds({...bounds, x: 20, visible: false});
        expect(second).toBe(first);
        expect(third).toBe(first);
        await third;
        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_viewport_bounds', {
            bounds: {...bounds, x: 20, visible: false},
        });
    });

    it('orders detach after an in-flight attach and coalesces duplicate detach requests', async () => {
        const attachment = deferred<ViewportStatus>();
        const unlisten = vi.fn();
        vi.mocked(listen).mockResolvedValue(unlisten);
        vi.mocked(invoke)
            .mockResolvedValueOnce(capabilities)
            .mockReturnValueOnce(attachment.promise)
            .mockResolvedValueOnce({...status, attached: false, visible: false});
        const service = TestBed.inject(EditorService);
        const attached = service.attachViewport(bounds);
        await vi.waitFor(() =>
            expect(invoke).toHaveBeenCalledWith('editor_viewport_attach', {bounds}),
        );
        const first = service.detachViewport();
        expect(service.detachViewport()).toBe(first);
        expect(
            vi.mocked(invoke).mock.calls.some(([operation]) => operation === 'editor_viewport_detach'),
        ).toBe(false);
        attachment.resolve(status);
        await Promise.all([attached, first]);
        expect(invoke).toHaveBeenLastCalledWith('editor_viewport_detach', undefined);
        expect(unlisten).toHaveBeenCalledTimes(1);
        expect(service.viewport()?.attached).toBe(false);
    });

    it('releases the native viewport after an in-flight attachment finishes during teardown', async () => {
        const attachment = deferred<ViewportStatus>();
        const unlisten = vi.fn();
        vi.mocked(listen).mockResolvedValue(unlisten);
        vi.mocked(invoke)
            .mockResolvedValueOnce(capabilities)
            .mockReturnValueOnce(attachment.promise)
            .mockResolvedValueOnce({...status, attached: false, visible: false});

        const service = TestBed.inject(EditorService);
        const attached = service.attachViewport(bounds);
        await vi.waitFor(() =>
            expect(invoke).toHaveBeenLastCalledWith('editor_viewport_attach', {bounds}),
        );

        TestBed.resetTestingModule();
        expect(unlisten).toHaveBeenCalledTimes(1);
        expect(invoke).toHaveBeenCalledTimes(2);

        attachment.resolve(status);
        await attached;
        await vi.waitFor(() => expect(invoke).toHaveBeenLastCalledWith('editor_viewport_detach'));
        expect(invoke).toHaveBeenCalledTimes(3);
    });

    it('keeps old and new owner bounds on their respective sides of lifecycle boundaries', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce(status)
            .mockResolvedValueOnce(capabilities)
            .mockResolvedValueOnce(status)
            .mockResolvedValueOnce(status);
        const service = TestBed.inject(EditorService);
        const oldBounds = service.updateViewportBounds({...bounds, x: 1});
        const attached = service.attachViewport(bounds);
        const newBounds = service.updateViewportBounds({...bounds, x: 2});
        expect(oldBounds).not.toBe(newBounds);
        await Promise.all([oldBounds, attached, newBounds]);
        expect(vi.mocked(invoke).mock.calls.map(([operation]) => operation)).toEqual([
            'editor_viewport_bounds',
            'editor_capabilities',
            'editor_viewport_attach',
            'editor_viewport_bounds',
        ]);
        expect(invoke).toHaveBeenLastCalledWith('editor_viewport_bounds', {
            bounds: {...bounds, x: 2},
        });
    });

    it('releases viewport ownership idempotently and allows the next owner to reserve it', () => {
        const service = TestBed.inject(EditorService);
        const release = service.reserveViewport();
        expect(() => service.reserveViewport()).toThrow('already owns');
        release();
        release();
        const next = service.reserveViewport();
        release(); // The first owner's stale release cannot release the new owner.
        expect(() => service.reserveViewport()).toThrow('already owns');
        next();
        expect(() => service.reserveViewport()).not.toThrow();
    });

    it('bounds document work at 256 pending calls without dropping queued requests', async () => {
        vi.mocked(invoke).mockResolvedValue(snapshot(0));
        const service = TestBed.inject(EditorService);
        const queued = Array.from({length: 256}, () => service.refresh());
        expect(service.pending()).toBe(256);
        await expect(service.refresh()).rejects.toMatchObject({kind: 'busy'});
        await Promise.all(queued);
        expect(invoke).toHaveBeenCalledTimes(256);
        expect(service.pending()).toBe(0);
    });

    it('keeps background compilation out of the document queue', async () => {
        const compiled = deferred<{path: string; asset_count: number; asset_bytes: number}>();
        vi.mocked(invoke).mockImplementation(async operation => {
            if (operation === 'editor_open_project') return snapshot(1);
            if (operation === 'editor_prepare_project_build') return {build_id: 4, path: 'D:/Exports/Game', asset_count: 4, asset_bytes: 1024};
            if (operation === 'editor_finish_project_build') return compiled.promise;
            if (operation === 'editor_capabilities') return capabilities;
            if (operation === 'editor_execute_incremental') return commandUpdate(snapshot(2));
            throw new Error(`Unexpected operation: ${operation}`);
        });
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const prepared = await service.prepareBuild('D:/Exports');
        const build = service.finishBuild(prepared.build_id);
        expect(service.busy()).toBe(false);
        await service.execute({type: 'select', keys: []});
        expect(service.snapshot()?.revision).toBe(2);
        expect(invoke).toHaveBeenCalledWith('editor_prepare_project_build', {destination: 'D:/Exports', expectedRevision: 1});
        expect(invoke).toHaveBeenCalledWith('editor_finish_project_build', {buildId: 4});
        const result = {path: 'D:/Exports/Game', asset_count: 4, asset_bytes: 1024};
        compiled.resolve(result);
        expect(await build).toEqual(result);
        expect(service.snapshot()?.revision).toBe(2);
    });

    it('does not stage an export queued against a replaced workspace', async () => {
        const replacement = deferred<EditorSnapshot>();
        vi.mocked(invoke).mockResolvedValueOnce(snapshot(8)).mockReturnValueOnce(replacement.promise);
        const service = TestBed.inject(EditorService);
        await service.openProject('first/project.json');
        const generation = service.workspaceGeneration();
        const opening = service.openProject('second/project.json');
        const staging = expect(service.prepareBuild('D:/Exports', generation, 8)).rejects.toThrow('workspace changed');

        replacement.resolve(snapshot(9));
        await opening;
        await staging;
        expect(invoke).toHaveBeenCalledTimes(2);
    });

    it('saves all documents through the revision queue and explicitly runs a recorded export', async () => {
        vi.mocked(invoke)
            .mockResolvedValueOnce({...snapshot(7), dirty: true, project_dirty: true})
            .mockResolvedValueOnce(snapshot(8))
            .mockResolvedValueOnce({path: 'D:/Exports/Game', process_id: 123});
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.saveAll();
        expect(invoke).toHaveBeenLastCalledWith('editor_save_all', {expectedRevision: 7});
        expect(service.snapshot()?.revision).toBe(8);
        expect(service.dirty()).toBe(false);
        expect(await service.runBuild('D:/Exports/Game')).toEqual({path: 'D:/Exports/Game', process_id: 123});
        expect(invoke).toHaveBeenLastCalledWith('editor_run_build', {expectedPath: 'D:/Exports/Game'});
    });

    it('adopts partial Save All results and clears their scope on project replacement', async () => {
        const files = [
            {path: 'scenes/main.json', outcome: 'written', message: null},
            {path: 'project.json', outcome: 'failed', message: 'Disk write failed'},
        ];
        const partial = {...snapshot(8), dirty: true, project_dirty: true};
        vi.mocked(invoke)
            .mockResolvedValueOnce({...snapshot(7), dirty: true})
            .mockResolvedValueOnce({...capabilities, document_recovery_supported: true})
            .mockResolvedValueOnce({snapshot: partial, files})
            .mockResolvedValueOnce(snapshot(9));
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        await service.loadCapabilities();
        await service.saveAll();
        expect(invoke).toHaveBeenLastCalledWith('editor_save_all_report', {expectedRevision: 7});
        expect(service.snapshot()).toEqual(partial);
        expect(service.savedFiles()).toEqual(files);
        await service.openProject('second/project.json');
        expect(service.savedFiles()).toEqual([]);
    });

    it('refuses to apply recovery reviewed against a replaced workspace', async () => {
        const replacement = deferred<EditorSnapshot>();
        vi.mocked(invoke)
            .mockResolvedValueOnce(snapshot(1))
            .mockResolvedValueOnce({
                workspace_generation: 12, revision: 1,
                offer: {token: Array(32).fill(8), files: ['scenes/main.json'], issue: null, captured_at_ms: 0},
            })
            .mockReturnValueOnce(replacement.promise);
        const service = TestBed.inject(EditorService);
        await service.openProject('project.json');
        const generation = service.workspaceGeneration();
        const review = await service.reviewDocumentRecovery(generation);
        const opening = service.openProject('second/project.json');
        const applying = expect(service.applyDocumentRecovery(generation, review, true)).rejects.toThrow('workspace changed');
        replacement.resolve(snapshot(2));
        await opening;
        await applying;
        expect(invoke).toHaveBeenCalledTimes(3);
    });

    it('cleans up a native listener that resolves after its Angular owner was destroyed', async () => {
        const subscription = deferred<() => void>();
        vi.mocked(listen).mockReturnValueOnce(subscription.promise);
        const service = TestBed.inject(EditorService);
        const pending = service.listenViewportInput(vi.fn());
        TestBed.resetTestingModule();
        const unlisten = vi.fn();
        subscription.resolve(unlisten);
        const stop = await pending;
        expect(unlisten).toHaveBeenCalledTimes(1);
        stop();
        expect(unlisten).toHaveBeenCalledTimes(1);
    });
});
