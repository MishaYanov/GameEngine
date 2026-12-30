// python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/presentation.mjs target/creation-finish/debug
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdirSync, mkdtempSync, readFileSync, renameSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {generate, name} from './generate.mjs';
import {journey} from './route.mjs';

const feature = process.env.GAME_ENGINE_FEATURE_DIR;
if (!feature) throw new Error('Run through scripts/feature_build.py run');
const dir = mkdtempSync(join(feature, 'presentation-'));
const tools = resolve(process.argv[2] ?? join(process.env.CARGO_TARGET_DIR, 'debug'));
const source = join(dir, 'source');
const manifest = generate(source);
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const write = (path, value) => writeFileSync(path, JSON.stringify(value));
const assets = join(source, 'assets');
const project = read(manifest);
const woodland = join(assets, 'scenes/woodland.json');
const scene = read(woodland);
const mesh = (scene, key) => scene.entities.find(e => e.key === key)
    .components.find(c => c.data.kind === 'mesh_renderer').data.material;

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
const {actions} = journey();
const end = actions.findIndex(action => action.label === 'gathered');
assert.ok(end > 0);
const route = join(dir, 'gather.json');
write(route, {schema_version: 7, actions: [...actions.slice(0, end + 1), {type: 'tick', count: 320}]});

function run(tool, args, rejection) {
    const result = spawnSync(join(tools, tool + (process.platform === 'win32' ? '.exe' : '')), args, {
        cwd: dir, encoding: 'utf8', timeout: 45_000, maxBuffer: 2 ** 20,
        env: {...process.env, ENGINE_LOG_DIR: join(dir, 'logs')},
    });
    if (result.error) throw result.error;
    if (rejection) {
        assert.ok(result.status > 0, 'Expected rejection of ' + rejection);
        assert.match(result.stderr + result.stdout, rejection);
    } else {
        assert.equal(result.status, 0, result.stderr + result.stdout);
    }
    return result.stdout;
}

function replay(file, label) {
    const state = join(dir, label + '.json');
    const result = JSON.parse(run('engine-headless', ['--project', file, '--replay', route, '--state-output', state]));
    const final = read(state);
    assert.equal(result.markers.find(marker => marker.label === 'gathered').score, 1);
    assert.equal(mesh(final, 'floor').binding.asset_id, id);
    const triggers = result.scene_audio_events.filter(e => e.kind === 'trigger').map(e => e.onset);
    assert.deepEqual(triggers.filter(e => e.cause.kind === 'sequence').map(e => [e.tick, e.cause.instance]),
        [[210, 'rain-start'], [240, 'rain-end'], [470, 'rain-start'], [500, 'rain-end']]);
    assert.equal(triggers.filter(e => e.cause.name === 'gather').length, 1);
    assert.deepEqual(mesh(final, 'arch').base_color_factor, [1, .95, .56, 1]);
    return {hash: result.state_hash, triggers, final};
}

const original = replay(manifest, 'original');
const stage = join(dir, 'stage');
mkdirSync(stage);
run('compiler', ['--stage', manifest, stage]);
const invalid = ['--project', manifest, '--replay', route];
pool(1.1);
run('engine-headless', invalid, /planar_reflection requires/);
pool(.8);
ripple.value = 1.1;
write(manifest, project);
run('engine-headless', invalid, /Material reflection must/);
ripple.value = .95;
// The disc exists in another scene. Failure here verifies that gather really
// dispatches the material action against live objects, beyond schema checks.
ripple.entity = 'disc';
write(manifest, project);
run('engine-headless', invalid, /Missing live material target disc/);
ripple.entity = 'floor';
wet.wet_intensity = 1.1;
write(manifest, project);
run('engine-headless', invalid, /wet intensity must/);
renameSync(source, source + '-offline');
const packaged = join(stage, name);
assert.deepEqual(read(join(packaged, 'assets', path)).parameters, parameters);
assert.deepEqual(replay(join(packaged, 'project.json'), 'staged'), original);
console.log('Source and staged floor binding, material cues, tint, weather sequence timing and invalid inputs passed.');
console.log('Headless omits live scalar snapshots and rendered reflections, wet surfaces, fog and rain pixels.');
