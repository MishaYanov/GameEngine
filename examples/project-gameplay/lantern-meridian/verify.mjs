// python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/verify.mjs
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdirSync, mkdtempSync, readFileSync, readdirSync, renameSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {generate, name} from './generate.mjs';

const feature = process.env.GAME_ENGINE_FEATURE_DIR;
if (!feature) throw new Error('Run this check through scripts/feature_build.py run');
const dir = mkdtempSync(join(feature, 'meridian-'));
process.env.ENGINE_LOG_DIR = join(dir, 'logs');
const source = join(dir, 'source');
const manifest = generate(source);
const tools = resolve(process.argv[2] ?? join(process.env.CARGO_TARGET_DIR, 'debug'));
if (!process.argv[2]) {
    execFileSync('cargo', ['build', '--locked', '--offline', '-p', 'compiler', '-p', 'engine-headless'], {stdio: 'inherit'});
}
const exe = tool => join(tools, tool + (process.platform === 'win32' ? '.exe' : ''));
const stage = join(dir, 'stage');
mkdirSync(stage);
execFileSync(exe('compiler'), ['--stage', manifest, stage], {stdio: 'inherit'});

const actions = [{type: 'command', command: {type: 'start_play'}}];
const expected = [];
function mark(label, scene, score, completed = false) {
    actions.push({type: 'mark', label});
    expected.push([label, scene, score, completed]);
}
function hold(count, ...keys) {
    actions.push({type: 'keyboard_input', keys: keys.map(key => 'Key' + key)}, {type: 'tick', count});
}
function press(key) {
    hold(1, key);
    hold(3);
}
hold(2);
hold(80, 'W');
mark('blocked-by-log', 'woodland', 0);
hold(114, 'W', 'C');
hold(5);
mark('gathered', 'woodland', 1);
press('E');
press('E');
mark('blocked-by-shield', 'workshop', 1);
hold(28, 'D');
hold(10);
press('E');
mark('focused', 'workshop', 2);
press('E');
press('E');
mark('aligning', 'observatory', 2);
hold(95);
mark('dawn', 'observatory', 3, true);
press('Q');
press('Q');
mark('return', 'woodland', 1);
press('E');
press('E');
mark('restored', 'observatory', 3, true);

function verify(path, replay, markers) {
    const route = join(dir, 'route.json');
    const state = join(mkdtempSync(join(dir, 'result-')), 'state.json');
    writeFileSync(route, JSON.stringify({schema_version: 7, actions: replay}));
    const output = JSON.parse(execFileSync(exe('engine-headless'), [
        '--project', path, '--replay', route, '--state-output', state,
    ]));
    assert.deepEqual(output.markers.map(m => [m.label, m.scene_id, m.score, m.completed]), markers);
    const onsets = output.scene_audio_events.filter(op => op.kind === 'trigger').map(op => op.onset.cause);
    assert.deepEqual(onsets.map(cue => cue.name), ['gather', 'focus', 'kindle']);
    assert.ok(onsets[1].position[0] > .85, 'The focus sound must land beside the shield');
    return {hash: output.state_hash, variables: output.gameplay_variables, values: output.gameplay_values, scene: JSON.parse(readFileSync(state))};
}

const before = verify(manifest, actions, expected);
assert.deepEqual(before.values, {ember: 1, dawn: 1});
const disc = before.scene.entities.find(e => e.key === 'disc');
assert.deepEqual(disc.components.find(c => c.data.kind === 'mesh_renderer').data.material.base_color_factor,
    [1, .61, .12, 1]);
assert.ok(before.variables.focus_point.position[0] > .85);
// Repeat the blocked and clear shots with absolute cursor samples instead of a locked reticle.
const absolute = JSON.parse(readFileSync(manifest));
absolute.gameplay_settings.targeting.center = false;
writeFileSync(manifest, JSON.stringify(absolute));
const pointed = actions.flatMap(action => action.type === 'keyboard_input' && action.keys.includes('KeyE')
    ? [{type: 'pointer_input', sample: [.5, .5, 1.5]}, action] : [action]);
const pointerResult = verify(manifest, pointed, expected);
assert.ok(Math.abs(pointerResult.variables.focus_point.position[0] - before.variables.focus_point.position[0]) < .001);
renameSync(source, source + '-offline');
const staged = join(stage, name);
assert.ok(!readdirSync(staged, {recursive: true}).some(path => path.endsWith('.rs')));
const packaged = join(staged, 'project.json');
assert.deepEqual(verify(packaged, actions, expected), before);
actions.push({type: 'restart_run'});
hold(2);
mark('fresh', 'woodland', 0);
const fresh = verify(packaged, actions, expected);
assert.deepEqual(fresh.values, {});
assert.equal(fresh.variables, undefined);
console.log(name + ' passed source, staged replay, revisit and restart checks.');
