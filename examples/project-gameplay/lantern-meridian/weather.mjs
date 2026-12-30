import {createHash} from 'node:crypto';
import {readFileSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {generate} from './generate.mjs';

const read = path => JSON.parse(readFileSync(path, 'utf8'));
const write = (path, value) => writeFileSync(path, JSON.stringify(value));
export const mesh = (scene, key) => scene.entities.find(e => e.key === key)
    .components.find(c => c.data.kind === 'mesh_renderer').data.material;

export function weather(source) {
    const manifest = generate(source);
    const assets = join(source, 'assets');
    const project = read(manifest);
    const woodland = join(assets, 'scenes/woodland.json');
    const scene = read(woodland);
    // Use a separate definition so the staging check must follow the floor binding.
    const id = '04e9a475-b7fe-452f-b775-3a491cf12a21';
    const path = 'pool.material.json';
    const parameters = {planar_reflection: {type: 'float', value: .8},
        reflection: {type: 'float', value: .2}, displacement: {type: 'float', value: 0}};
    const catalog = read(join(assets, 'asset-catalog.json'));
    function pool(weight) {
        parameters.planar_reflection.value = weight;
        const bytes = Buffer.from(JSON.stringify({schema_version: 1, parameters}));
        writeFileSync(join(assets, path), bytes);
        const record = {id, path, kind: 'material', revision: 1, bytes: bytes.length,
            fingerprint: createHash('sha256').update(bytes).digest('hex')};
        write(join(assets, 'asset-catalog.json'), {...catalog, assets: [...catalog.assets, record]});
    }
    pool(.8);
    mesh(scene, 'floor').binding = {asset_id: id};
    const ripple = {kind: 'material', entity: 'floor', parameter: 'reflection', value: .95, duration_ticks: 8};
    project.gameplay_settings.effects.push({event: 'gather', tick: 0, action: ripple},
        {event: 'gather', tick: 3, action: {...ripple, parameter: 'displacement', value: .06}});

    // An independent sequence sound at each weather key makes profile crossings
    // observable without a renderer or an audio device. Start after the pickup
    // so sequence input capture cannot interrupt the held movement keys.
    const cue = structuredClone(scene.entities.find(e => e.key === 'spark'));
    cue.name = cue.key = 'weather-cue';
    delete cue.components[0].data.settings.event;
    scene.entities.push(cue, {key: 'rain', name: 'Rain', transform: {position: [0, 4, 0], scale: [1, 1, 1], rotation: [0, 0, 0]},
        components: [{id: 'rain', enabled: true, schema_version: 1, data: {kind: 'particle_emitter', settings: {
            rate_per_second: 40, lifetime_seconds: .8, speed: 4, spread_degrees: 6, emission_direction: 'down',
            gravity: -3, size: .05, color: [.6, .7, .9], seed: 7, spawn_radius: 2}}}]});
    write(woodland, scene);
    const dry = {sun_direction: [-.25, -1, -.45], sun_color: [1, .88, .74], sun_intensity: 1.6,
        sky_zenith: [.1, .3, .8], sky_horizon: [.5, .6, .7], sky_exposure_ev: 0, ambient_linear: [.64, .68, .8],
        fog_density: 0, precipitation_scale: 0, wet_intensity: 0};
    const wet = {...dry, sun_intensity: .4, fog_density: .06, precipitation_scale: 1, wet_intensity: .9};
    project.environment = {profiles: [{id: 'shower', schema_version: 1, duration_ticks: 260, start_phase_ticks: 0,
        members: [{scene_id: 'woodland', sun: 'sun', precipitation: 'rain', cue_bindings: {wet: 'rain-start', dry: 'rain-end'}}],
        keyframes: [{tick: 0, values: dry}, {tick: 210, values: wet, cue_slot: 'wet'},
            {tick: 240, values: dry, cue_slot: 'dry'}]}]};
    project.sequences = {assets: [{id: 'weather', schema_version: 1, duration_ms: 200,
        cues: [{at_ms: 0, action: {kind: 'audio', role: 'sound'}}]}],
        instances: ['rain-start', 'rain-end'].map(id => ({id, scene_id: 'woodland', sequence_id: 'weather',
            bindings: {sound: 'weather-cue'}, once_per_entry: false}))};
    write(manifest, project);
    return {manifest, project, id, path, parameters, pool, wet, dry, ripple};
}
