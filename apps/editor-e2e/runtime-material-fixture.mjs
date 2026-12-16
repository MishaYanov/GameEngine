import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {camera, hash, plate, rgbaPng} from './material-fixture.mjs';

const component = (id, data) => ({id, schema_version: 1, enabled: true, data});
const entity = (key, position, components, scale = [1, 1, 1]) => ({
    key, name: key, active: true, transform: {position, rotation: [0, 0, 0], scale}, components,
});
const box = (half_extents, sensor = false) => component('shape', {
    kind: 'collider', collider: {kind: 'box', half_extents, offset: [0, 0, 0], interaction: {sensor}},
});

/** Static reference patches let the native tests compare nonlinear displayed colors directly. */
export async function writeRuntimeMaterialFixture(root) {
    const asset = 'models/shared.glb';
    const scene = 'scenes/materials.json';
    await Promise.all(['scenes', 'models'].map(dir => mkdir(join(root, 'assets', dir), {recursive: true})));
    const texture = rgbaPng(24, 8, x => x < 8 ? [237, 32, 24, 255] : x < 16 ? [23, 184, 33, 255] : [37, 54, 218, 255]);
    const model = plate({pbrMetallicRoughness: {baseColorTexture: {index: 0}, metallicFactor: 0, roughnessFactor: 1}}, texture);
    const mesh = (key, x, y, saturation) => entity(key, [x, y, 1], [component('mesh', {
        kind: 'mesh_renderer', model_path: asset, mesh_index: 0,
        material: {base_color_factor: [1, 1, 1, 1], pbr: {}, saturation},
    })], [2.7, 1.7, 1]);
    const definition = {
        schema_version: 1, initial: 'idle',
        inputs: [{id: 'activate', sensor: 'zone', actor: 'actor', action: 'interact', signal: 'activated'}],
        states: [
            {id: 'idle', on_enter: [], transitions: [{when: {kind: 'signal', signal: 'activated', source: null}, next: 'active'}]},
            {id: 'active', transitions: [], on_enter: [
                {kind: 'set_material_float', entity: 'target', parameter: 'saturation', value: 1, duration_ticks: 120},
            ]},
        ],
    };
    const entities = [
        mesh('target', -1.6, 4.2, 0), mesh('control', 1.6, 4.2, 0),
        mesh('half', -1.6, 1.8, .5), mesh('full', 1.6, 1.8, 1),
        entity('ground', [0, -.5, 5], [box([5, .5, 5])]),
        entity('actor', [0, .925, 5], [box([.26, .9, .22]),
            component('motor', {kind: 'character_controller', settings: {walk_speed: 3, ground_acceleration: 30,
                air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .035,
                step_height: .15, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump'}}),
            component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}})]),
        entity('zone', [0, 1, 5], [box([2, 1, 2], true),
            component('logic', {kind: 'native_behavior', behavior: {kind: 'state_machine', definition}})]),
    ];
    const manifest = join(root, 'project.json');
    await Promise.all([
        writeFile(join(root, 'assets', asset), model),
        writeFile(join(root, 'assets', scene), JSON.stringify({schema_version: 1, camera, bindings: {}, lights: [],
            environment: {ambient_linear: [.95, .95, .95], sky_exposure_ev: 0}, entities})),
        writeFile(manifest, JSON.stringify({schema_version: 1, name: 'Runtime Materials', fixed_hz: 60,
            max_catchup_steps: 8, startup_scene_id: 'materials', scenes: [{id: 'materials', asset_path: scene}], behaviors: [],
            input_profile: {schema_version: 1, movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'r'},
                actions: [{id: 'jump', key: 'j'}, {id: 'interact', key: 'w'}]}})),
    ]);
    return manifest;
}

/** One catalog identity shared by both scenes. Only the half reference overrides it locally. */
export async function addSharedMaterial(root, initial, parameter = 'saturation') {
    const assets = join(root, 'assets');
    const id = '10000000-0000-4000-8000-000000000001';
    const path = 'materials/shared.material.json';
    const definition = Buffer.from(JSON.stringify({schema_version: 1, parameters: {
        [parameter]: {type: 'float', value: initial}, base_color: {type: 'color', value: [1, 1, 1, 1]},
    }}));
    await mkdir(join(assets, 'materials'));
    await writeFile(join(assets, path), definition);
    await writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: [{
        id, path, kind: 'material', revision: 1, fingerprint: hash(definition), bytes: definition.length,
    }]}));
    const manifest = join(root, 'project.json');
    const project = JSON.parse(await readFile(manifest, 'utf8'));
    const second = {id: 'secondary', asset_path: 'scenes/secondary.json'};
    project.scenes.push(second);
    const scene = JSON.parse(await readFile(join(assets, project.scenes[0].asset_path), 'utf8'));
    const logic = scene.entities.find(entity => entity.key === 'zone').components[1].data.behavior.definition;
    logic.states[1].on_enter[0].parameter = parameter;
    for (const key of ['target', 'control', 'half']) {
        const material = scene.entities.find(entity => entity.key === key).components[0].data.material;
        delete material.saturation;
        material.binding = {asset_id: id, overrides: key === 'half' ? {[parameter]: {type: 'float', value: .5}} : {}};
    }
    for (const {asset_path} of project.scenes) await writeFile(join(assets, asset_path), JSON.stringify(scene));
    await writeFile(manifest, JSON.stringify(project));
}

/** Freeze one emitter while its sibling, input and material animation continue. */
export async function addEnvironmentHold(root) {
    const file = join(root, 'assets/scenes/materials.json');
    const scene = JSON.parse(await readFile(file, 'utf8'));
    const logic = scene.entities.find(entity => entity.key === 'zone').components[1].data.behavior.definition;
    const scale = scale_milli => ({kind: 'set_environment_scale', scale_milli});
    logic.states[0].on_enter.push(scale(0));
    logic.states[1].transitions.push({when: {kind: 'after_ticks', ticks: 150}, next: 'resume'});
    logic.states.push({id: 'resume', on_enter: [scale(1000)], transitions: []});
    for (const x of [-4, 4]) {
        scene.entities.push(entity(x < 0 ? 'environment' : 'gameplay', [x, 2, 1], [component('emitter', {
            kind: 'particle_emitter', settings: {
                environment_time: x < 0, rate_per_second: 90, lifetime_seconds: 1.2, speed: 2,
                spread_degrees: 4, emission_direction: 'up', gravity: 0, size: .3, color: [1, .05, .03], seed: 14,
            },
        })]));
    }
    await writeFile(file, JSON.stringify(scene));
}
