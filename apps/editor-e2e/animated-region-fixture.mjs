import {copyFile, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export const name = 'Streamed Animation Courtyard';
export const worldId = 'courtyard';
export const northId = 'courtyard-north';
export const southId = 'courtyard-south';
export const optionalId = 'side-garden';
export const animationKey = 'courtyard-loop';
export const animationAsset = 'characters/two-joint.glb';
export const residency = {world: worldId, max_resident_cells: 2,
    max_retained_cpu_bytes: 16 * 1024 * 1024, max_live_gpu_bytes: 16 * 1024 * 1024};

export async function writeAnimatedRegionFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes', 'characters'].map(path => mkdir(join(assets, path), {recursive: true})));
    const readGame = (path) => readFile(new URL(`../game/assets/${path}`, import.meta.url), 'utf8');
    const archive = JSON.parse(await readGame('scenes/animation-room.json'));
    const originalLoop = archive.entities.find(entity => entity.key === 'clip-demo');
    if (!originalLoop) throw new Error('The test asset must contain a standalone native loop');
    const loop = {...originalLoop, key: animationKey, name: 'Animated courtyard prop',
        transform: {position: [1.6, .9, 2.2], rotation: [0, 0, 0], scale: [1, 1, 1]},
        components: originalLoop.components.map(component => component.data.kind === 'animation'
            ? {...component, data: {...component.data, settings: {...component.data.settings,
                speed_numerator: 7, speed_denominator: 16}}}
            : component)};
    const catalog = JSON.parse(await readGame('asset-catalog.json'));
    catalog.assets = catalog.assets.filter(asset => asset.path === animationAsset);
    if (catalog.assets.length !== 1) throw new Error('The animated prop requires its real catalog receipt');
    const camera = {position: [0, 6.8, 10], pitch: -.52, yaw: 0, vertical_fov: .9, near: .1, far: 65};
    const scene = entities => ({schema_version: 8, camera, lights: [], bindings: {}, entities});
    const owner = scene([
        entity('floor', [0, -.24, 0], [mesh([.40, .42, .5, 1]), box('floor-shape', [.5, .5, .5])], [16, .48, 28]),
        entity('walker', [0, .925, 4.8], [mesh([.76, .23, .09, 1]), box('body', [.26, .9, .22]),
            component('motor', {kind: 'character_controller', settings: {walk_speed: 3, ground_acceleration: 30,
                air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .035,
                step_height: .15, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump'}}),
            component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}}),
        ]),
    ]);
    const installed = new Map([[worldId, owner], [northId, scene([
        entity('north-column', [-1.8, .8, -2], [mesh([.4, .58, .29, 1])], [.6, 1.6, .6]),
    ])], [southId, scene([loop])], [optionalId, scene([
        entity('garden-post', [1.5, .5, 4.3], [mesh([.25, .46, .72, 1])], [.5, 1, .5]),
    ])]]);
    const region = (id, min, max, preload, release) => ({world: worldId, scene: id,
        bounds: {min, max}, preload_distance: preload, release_distance: release});
    const scenePath = id => `scenes/${id}.json`;
    const project = {schema_version: 3, name, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: worldId,
        scenes: [...installed.keys()].map(id => ({id, asset_path: scenePath(id)})), behaviors: [],
        input_profile: {schema_version: 1, movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
            actions: [{id: 'jump', key: 'space'}]},
        world_regions: [region(northId, [-5, -4, -10], [5, 4, 0], 1.6, 3),
            region(southId, [-5, -4, 0], [5, 4, 4.5], 1.6, 3),
            region(optionalId, [1.25, -4, 3], [3, 4, 5], 2, 9)],
        world_residency: [{...residency, max_resident_cells: 3}],
    };
    const manifest = join(root, 'project.json');
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        copyFile(new URL('../game/assets/characters/two-joint.glb', import.meta.url), join(assets, animationAsset)),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify(catalog)),
        ...[...installed.entries()].map(([id, document]) => writeFile(join(assets, scenePath(id)), JSON.stringify(document))),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    return manifest;
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function mesh(color) {
    return component('mesh', {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: color}});
}

function box(id, halfExtents) {
    return component(id, {kind: 'collider', collider: {kind: 'box', half_extents: halfExtents, offset: [0, 0, 0]}});
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}
