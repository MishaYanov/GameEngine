// python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/presentation.mjs target/creation-finish/debug
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {weather, mesh} from './weather.mjs';
import {copyFileSync, mkdirSync, mkdtempSync, readFileSync, renameSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {name} from './generate.mjs';
import {journey} from './route.mjs';

const feature = process.env.GAME_ENGINE_FEATURE_DIR;
if (!feature) throw new Error('Run through scripts/feature_build.py run');
const dir = mkdtempSync(join(feature, 'presentation-'));
const tools = resolve(process.argv[2] ?? join(process.env.CARGO_TARGET_DIR, 'debug'));
const source = join(dir, 'source');
const read = path => JSON.parse(readFileSync(path, 'utf8'));
const write = (path, value) => writeFileSync(path, JSON.stringify(value));
const {manifest, project, id, path, parameters, pool, wet, ripple} = weather(source);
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
if (process.argv.includes('--render')) {
    const {render, compare} = await import('./render.mjs');
    const draw = label => {
        const output = join(dir, label);
        mkdirSync(output);
        run('compiler', ['--stage', manifest, output]);
        copyFileSync(join(tools, 'game.exe'), join(output, name, 'game.exe'));
        return render(join(output, name, 'game.exe'), join(output, 'profile'));
    };
    const originalKeys = project.environment.profiles[0].keyframes;
    const keys = structuredClone(originalKeys);
    project.environment.profiles[0].keyframes = keys;
    for (const key of keys) key.values = originalKeys[0].values;
    write(manifest, project);
    const dry = await draw('clear');
    pool(0);
    compare('Planar reflection', dry, await draw('matte'));
    pool(.8);
    for (const key of keys) key.values = wet;
    write(manifest, project);
    compare('Weather', dry, await draw('shower'));
    project.environment.profiles[0].keyframes = originalKeys;
    write(manifest, project);
}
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
