import {createHash} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

export const projectName = 'Courtyard Environment and Acoustics';
export const sceneId = 'courtyard';
export const secondSceneId = 'annex';
export const profileId = 'court-weather';
export const rainSubtitle = 'Rain reaches the courtyard';
export const clearingSubtitle = 'The sky clears';
export const rainyPhase = 135;
export const hudAnchor = [.13, .14];
export const ambienceId = '64a7be81-58f3-4a03-b888-1a43da032721';
export const ambiencePath = 'audio/court-ambience.wav';
const cueId = '993ecc46-5c23-4d77-a647-dd7253226f59';
const cuePath = 'audio/rain-signal.wav';
const hudId = '5d784262-fe3c-436d-a41d-ad08ae6c38dc';
const hudPath = 'ui/phase-control.ui.json';
const camera = {position: [0, 1.6, 6], pitch: 0, yaw: 0, vertical_fov: .86, near: .1, far: 60};

export async function writeEnvironmentAcousticsFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'models', 'audio', 'ui'].map(dir => mkdir(join(assets, dir), {recursive: true})));
    const records = [
        {id: ambienceId, path: ambiencePath, kind: 'audio_clip', payload: wave(2, [[300, 230], [3400, 230]])},
        {id: cueId, path: cuePath, kind: 'audio_clip', payload: wave(.2, [[700, 250]], true)},
        {id: hudId, path: hudPath, kind: 'ui_document', payload: JSON.stringify({schema_version: 1,
            reference_size: [1920, 1080], widgets: [{id: 'control', label: 'Phase reference swatch', kind: 'panel',
                anchor: hudAnchor, pivot: [.5, .5], offset: [0, 0], size: [150, 94], color: [.09, .8, .17, 1]}]})},
    ];
    const catalog = records.map(({payload, ...record}) => ({...record, revision: 1,
        bytes: Buffer.byteLength(payload), fingerprint: digest(payload)}));
    const dry = weather([.65, .1, .025], [.58, .13, .045], [.42, .32, .24], 0, 0, 0);
    const rain = weather([.015, .11, .62], [.036, .15, .56], [.17, .23, .34], .06, 1, .85);
    const members = [sceneId, secondSceneId].map(scene_id => ({scene_id, sun: 'courtyard-sun', precipitation: 'rain',
        cue_bindings: {rain: `rain-${scene_id}`, clear: `clear-${scene_id}`}}));
    const project = {schema_version: 3, name: projectName, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: sceneId,
        behaviors: [], game_hud: hudId, scenes: members.map(({scene_id}) => ({id: scene_id, asset_path: `scenes/${scene_id}.json`})),
        environment: {profiles: [{id: profileId, schema_version: 1, duration_ticks: 360, start_phase_ticks: 0, members,
            keyframes: [{tick: 0, values: dry}, {tick: 56, values: dry}, {tick: 108, values: rain, cue_slot: 'rain'},
                {tick: 200, values: rain}, {tick: 255, values: dry, cue_slot: 'clear'}]}]},
        sequences: {
            assets: [
                {id: 'rain-warning', schema_version: 1, duration_ms: 1100, cues: [
                    {at_ms: 0, action: {kind: 'subtitle', text: rainSubtitle, duration_ms: 1000}},
                    {at_ms: 100, action: {kind: 'audio', role: 'sound'}},
                ]},
                {id: 'clearing', schema_version: 1, duration_ms: 950, cues: [
                    {at_ms: 0, action: {kind: 'subtitle', text: clearingSubtitle, duration_ms: 800}},
                ]},
            ],
            instances: members.flatMap(({scene_id}) => [
                {id: `rain-${scene_id}`, scene_id, sequence_id: 'rain-warning', bindings: {sound: 'rain-cue'}, once_per_entry: false},
                {id: `clear-${scene_id}`, scene_id, sequence_id: 'clearing', once_per_entry: false},
            ]),
        },
    };
    const neutral = [.12, .36, .14];
    const document = {schema_version: 8, camera, bindings: {}, environment: {active_sky: 'authored-sky', ambient_linear: [.3, .3, .3]},
        lights: [{key: 'courtyard-sun', name: 'Courtyard sun', kind: 'directional', position: [0, 0, 0],
            direction: [.08, -.98, -.14], color: [1, .91, .73], intensity: 2.1, range: 25}],
        entities: [
            entity('authored-sky', [0, 0, 0], [component('sky', {kind: 'sky', settings: {zenith: neutral, horizon: neutral, yaw_degrees: 0}})]),
            entity('floor', [0, -.24, 0], [mesh([.44, .45, .48, 1])], [20, .48, 20]),
            entity('wall', [-1.1, 1.2, 2.6], [mesh([.33, .27, .23, 1]), component('stone-wall', {kind: 'collider',
                collider: {kind: 'box', half_extents: [.5, .5, .5], offset: [0, 0, 0]}})], [1.5, 2.4, .38]),
            entity('ambience', [-2.35, 1.4, -1], [component('speaker', {kind: 'audio_source', settings: {
                clip: {asset: ambienceId}, gain: .32, loop: true, playback: 'on_scene_enter', bus: 'effects',
                spatial: {mode: 'spatial', near: 1, far: 28}, occlusion: true}})]),
            entity('rain-cue', [0, 1.6, 3], [component('cue', {kind: 'audio_source', settings: {
                clip: {asset: cueId}, gain: .28, loop: false, playback: 'on_event', bus: 'effects'}})]),
            entity('rain', [2, 3.2, 1], [component('particles', {kind: 'particle_emitter', settings: {
                rate_per_second: 44, lifetime_seconds: .75, speed: 3.8, spread_degrees: 8, emission_direction: 'down',
                gravity: -3.0, size: .07, color: [.55, .74, .96], seed: 51, spawn_radius: 1.4}})]),
        ],
    };
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const manifest = join(root, 'project.json');
    await Promise.all([
        writeFile(join(assets, 'models/cube.glb'), cube),
        ...records.map(record => writeFile(join(assets, record.path), record.payload)),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: catalog})),
        ...members.map(({scene_id}) => writeFile(join(assets, `scenes/${scene_id}.json`), JSON.stringify(document))),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    return manifest;
}

export function digest(payload) {
    return createHash('sha256').update(payload).digest('hex');
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function mesh(color) {
    return component('mesh', {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: color}});
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}

function weather(zenith, horizon, ambient, fog, precipitation, wet) {
    return {sun_direction: [.08, -.98, -.14], sun_color: precipitation ? [.68, .79, 1] : [1, .91, .73],
        sun_intensity: precipitation ? .55 : 2.1, sky_zenith: zenith, sky_horizon: horizon, sky_exposure_ev: 0,
        ambient_linear: ambient, fog_density: fog, precipitation_scale: precipitation, wet_intensity: wet};
}

function wave(seconds, tones, fade = false) {
    const rate = 16000;
    const samples = rate * seconds;
    const wav = Buffer.alloc(44 + samples * 2);
    wav.write('RIFF', 0, 'ascii');
    wav.writeUInt32LE(wav.length - 8, 4);
    wav.write('WAVEfmt ', 8, 'ascii');
    wav.writeUInt32LE(16, 16);
    wav.writeUInt16LE(1, 20);
    wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(rate, 24);
    wav.writeUInt32LE(rate * 2, 28);
    wav.writeUInt16LE(2, 32);
    wav.writeUInt16LE(16, 34);
    wav.write('data', 36, 'ascii');
    wav.writeUInt32LE(samples * 2, 40);
    for (let index = 0; index < samples; index++) {
        const sample = tones.reduce((sum, [hz, gain]) => sum + gain * Math.sin(2 * Math.PI * hz * index / rate), 0);
        wav.writeInt16LE(Math.round(sample * (fade ? Math.sin(Math.PI * index / samples) ** 2 : 1)), 44 + index * 2);
    }
    return wav;
}
