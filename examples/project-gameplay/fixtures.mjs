// Materialize both projects in disposable directories. No engine source or catalog changes.
import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {copyFileSync, cpSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';

const root = resolve('target/stock-modules');
export const bin = join(root, 'stock');

function entity(key, position, scale, color, halfExtents) {
    const components = [];
    if (color) components.push({id: 'mesh', schema_version: 1, enabled: true, data: {
        kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: [...color, 1]}
    }});
    if (halfExtents) components.push({id: 'body', schema_version: 1, enabled: true, data: {
        kind: 'collider', collider: {kind: 'box', offset: [0, 0, 0], half_extents: halfExtents,
            ...(key === 'arrival' ? {interaction: {sensor: true}} : {})}
    }});
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}

const entrance = [
    entity('actor', [0, .5, 2], [.6, 1, .6], [.92, .67, .18], [.5, .5, .5]),
    entity('arrival', [0, .5, 2], [1, 1, 1], null, [1, 1, 1]),
];

export const games = [
    {
        id: 'paint', name: 'Paint Rooms',
        settings: {actions: ['interact', 'apply'], objects: ['bucket', 'seal', 'actor', 'arrival']},
        scenes: {
            studio: [...entrance,
                entity('bucket', [-1.6, .5, 0], [1, 1, 1], [.03, .38, .95]),
                entity('seal', [1.6, 1, 0], [1.6, 2, .4], [.5, .5, .5])],
            hall: [...entrance, entity('column', [0, 1.5, 0], [1, 3, 1], [.38, .1, .55])],
        },
        // Physical key, scene, objective, detail, score, completion.
        steps: [
            ['', 'studio', 'Paint Empty', 'Seal gray', 0, false],
            ['W', 'studio', 'Paint Azure', 'Seal gray', 0, false],
            ['S', 'studio', 'Paint Azure', 'Seal Azure', 1, false],
            ['W', 'hall', 'Paint Azure', 'Hall arrived', 1, false],
            ['W', 'studio', 'Paint Azure', 'Seal Azure', 1, false],
            ['S', 'studio', 'Paint Azure', 'Seal Azure', 1, true],
        ],
    },
    {
        id: 'signal', name: 'Signal Tower',
        settings: {actions: ['north', 'south'], objects: ['left', 'middle', 'right'],
            save_id: 'sequence_test', save_version: 1},
        scenes: {
            tower: [
                entity('base', [0, .4, 0], [6.5, .8, 1.6], [.36, .25, .18]),
                ...['left', 'middle', 'right'].map((id, i) =>
                    entity(id, [(i - 1) * 2, 1.8, 0], [1.2, 2, 1.2], [.12, .14, .2])),
            ],
        },
        steps: [
            ['', 'tower', 'Signal Tower', 'Send north', 0, false],
            ['W', 'tower', 'Signal Tower', 'Send south', 1, false],
            ['W', 'tower', 'Signal Tower', 'Send north', 0, false],
            ['W', 'tower', 'Signal Tower', 'Send south', 1, false],
            ['S', 'tower', 'Signal Tower', 'Repeat north', 2, false],
            ['W', 'tower', 'Signal Tower', 'Beacon active', 3, true],
        ],
    },
];

export function state(status) {
    const {objective, detail, score, completed} = status.gameplay;
    return [status.scene_id, objective, detail, score, completed];
}

export function digest(path) {
    return createHash('sha256').update(readFileSync(path)).digest('hex');
}

export function packagedModule(path) {
    const files = readdirSync(path, {recursive: true});
    assert.ok(!files.some(name => /\.(rs|toml|py|mjs)$/i.test(name)), 'No source files in export');
    return digest(join(path, 'assets/gameplay/main.wasm'));
}

export function workspace(prefix) {
    mkdirSync(root, {recursive: true});
    const dir = mkdtempSync(join(root, prefix + '-'));
    process.env.TEMP = process.env.TMP = dir;
    process.env.ENGINE_LOG_DIR = join(dir, 'logs');
    return dir;
}

export function generate(dir, game) {
    const project = join(dir, game.id);
    const assets = join(project, 'assets');
    mkdirSync(join(assets, 'models'), {recursive: true});
    mkdirSync(join(assets, 'scenes'));
    copyFileSync('apps/editor-host/src-tauri/assets/primitives/cube.glb', join(assets, 'models/cube.glb'));
    cpSync(join(import.meta.dirname, game.id), join(assets, 'gameplay'), {recursive: true});
    const scenes = Object.entries(game.scenes).map(([id, objects]) => {
        const asset_path = 'scenes/' + id + '.json';
        const scene = {
            schema_version: 1, bindings: {}, lights: [],
            camera: {position: [0, 4, 9], pitch: -.35, yaw: 0, vertical_fov: .86, near: .1, far: 55},
            environment: {ambient_linear: [.8, .8, .8]},
            entities: [entity('floor', [0, -.1, 0], [10, .2, 7], [.18, .2, .26]), ...objects],
        };
        writeFileSync(join(assets, asset_path), JSON.stringify(scene, null, 2));
        return {id, asset_path};
    });
    const manifest = {
        schema_version: 1, name: game.name, fixed_hz: 60, max_catchup_steps: 8,
        gameplay_module: 'project', gameplay_settings: game.settings,
        startup_scene_id: scenes[0].id, scenes, behaviors: [],
        input_profile: {
            schema_version: 1,
            movement: {negative_x: 'arrow_left', positive_x: 'arrow_right', negative_y: 'arrow_down', positive_y: 'arrow_up'},
            actions: game.settings.actions.map((id, index) => ({id, key: ['w', 's'][index]})),
        },
    };
    writeFileSync(join(project, 'project.json'), JSON.stringify(manifest, null, 2));
    return project;
}

if (import.meta.main) {
    const dir = workspace('projects');
    for (const game of games) console.log(generate(dir, game));
}
