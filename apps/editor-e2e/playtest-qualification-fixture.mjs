import {copyFile, mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export const projectName = 'Covered Passage Playtest';
export const entry = 'passage';
export const destination = 'arrival';
export const checkpointOrder = ['court-entry', 'gate', 'hall-arrival'];
export const revisedCheckpointOrder = ['court-entry', 'gate', 'hall-revised'];

export async function writePlaytestFixture(root, revised = false) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const camera = {position: [0, 4, 9], pitch: -.42, yaw: 0, vertical_fov: .86, near: .1, far: 55};
    const scene = (bindings, entities) => ({schema_version: 8, camera, environment: {ambient_linear: [.8, .8, .8]},
        lights: [], bindings, entities: [
            entity('floor', [0, -.24, 0], [mesh([.40, .42, .5, 1]), box('floor-shape', [.5, .5, .5])], [18, .48, 18]),
            entity('walker', [0, .925, 5.2], [mesh([.76, .23, .09, 1]), box('body', [.26, .9, .22]),
                component('motor', {kind: 'character_controller', settings: {walk_speed: 3, ground_acceleration: 30,
                    air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .035,
                    step_height: .15, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump'}}),
                component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}}),
            ]), ...entities]});
    const first = scene({'playtest_checkpoint_court-entry': 'first-checkpoint', playtest_checkpoint_gate: 'gate-sensor'}, [
        entity('first-checkpoint', [0, 1, 3.65], [box('sensor', [1, 1, .20], true)]),
        entity('gate-sensor', [0, 1, 1.6], [box('sensor', [1, 1, .20], true)]),
        entity('arch-left', [-1.55, 1.2, 1.6], [mesh([.4, .26, .17, 1])], [.5, 2.4, .6]),
        entity('arch-right', [1.55, 1.2, 1.6], [mesh([.4, .26, .17, 1])], [.5, 2.4, .6]),
    ]);
    const finalName = revised ? revisedCheckpointOrder[2] : checkpointOrder[2];
    const second = scene({[`playtest_checkpoint_${finalName}`]: 'arrival-checkpoint'}, [
        entity('start-marker', [0, .925, 3.8], []),
        entity('arrival-checkpoint', [0, 1, 3.8], [box('sensor', [1, 1, .36], true)]),
        entity('hall-marker', [2, .95, .2], [mesh(revised ? [.2, .62, .2, 1] : [.2, .32, .82, 1])], [1, 1.9, .7]),
    ]);
    const scenePath = id => `scenes/${id}.json`;
    const manifest = join(root, 'project.json');
    const project = {schema_version: 3, name: projectName, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: entry,
        scenes: [entry, destination].map(id => ({id, asset_path: scenePath(id)})), behaviors: [],
        input_profile: {schema_version: 1, movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
            actions: [{id: 'jump', key: 'space'}]},
        scene_routes: [{id: 'gate-to-hall', from: entry, to: destination,
            activate: {kind: 'enter_sensor', sensor: 'gate-sensor', actor: 'walker'},
            arrival: 'start-marker', arrival_actor: 'walker'}],
    };
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(join(assets, scenePath(entry)), JSON.stringify(first)),
        writeFile(join(assets, scenePath(destination)), JSON.stringify(second)),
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

function box(id, halfExtents, sensor = false) {
    return component(id, {kind: 'collider', collider: {kind: 'box', half_extents: halfExtents, offset: [0, 0, 0],
        ...(sensor ? {interaction: {sensor: true}} : {})}});
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}
