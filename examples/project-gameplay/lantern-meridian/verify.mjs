// python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/verify.mjs
import {journey} from './route.mjs';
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

const {actions, expected, hold, mark} = journey();

function verify(path, replay, markers, trace = null) {
    const route = join(dir, 'route.json');
    const state = join(mkdtempSync(join(dir, 'result-')), 'state.json');
    writeFileSync(route, JSON.stringify({schema_version: 7, actions: replay}));
    const output = JSON.parse(execFileSync(exe('engine-headless'), [
        '--project', path, '--replay', route, '--state-output', state, ...(trace ? ['--playtest-output', trace] : []),
    ]));
    assert.deepEqual(output.markers.map(m => [m.label, m.scene_id, m.score, m.completed]), markers);
    assert.deepEqual(output.markers.filter(m => m.screen).map(m => [m.label, m.screen, m.simulation_scale]), [
        ['menu', 'menu', 1], ['inventory', 'inventory', 1], ['ring', 'compass', .25],
        ['page-one', 'book', 1], ['page-two', 'notes', 1],
    ]);
    const onsets = output.scene_audio_events.filter(op => op.kind === 'trigger').map(op => op.onset.cause);
    const steps = onsets.filter(cue => cue.kind === 'footstep');
    assert.ok(steps.length >= 3 && steps.every(cue => cue.actor === 'walker' && cue.surface === 'floor'));
    const strikes = onsets.filter(cue => cue.name === 'strike');
    assert.deepEqual(strikes.map(cue => Math.sign(cue.position[0])), [-1, 1]);
    const events = onsets.filter(cue => cue.kind !== 'footstep' && cue.name !== 'strike');
    assert.deepEqual(events.map(cue => cue.name), ['gather', 'chime', 'kindle']);
    assert.ok(events[1].position[0] > .85, 'The focus sound must land beside the shield');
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
// Switch to an overhead rig and place the shield between camera and lens.
// A change in aspect must move the pixel target without changing its world position.
const room = join(source, 'assets', 'scenes', 'workshop.json');
const scene = JSON.parse(readFileSync(room));
const shield = scene.entities.find(entity => entity.key === 'shield');
shield.transform.position = [0, 3.2, -2.9];
shield.transform.scale = [1.7, .4, .9];
const pitch = -Math.atan(5.725);
scene.camera = {position: [0, 8, -2], near: .06, far: 80, pitch, yaw: 0, vertical_fov: 1.02};
for (const ortho of [false, true]) {
    if (ortho) scene.camera.projection = {mode: 'orthographic', vertical_height: 8};
    writeFileSync(room, JSON.stringify(scene));
    const height = ortho ? 8 : 2 * Math.hypot(1, 5.725) * Math.tan(.51);
    for (const aspect of [1, 2]) {
        let clear = false;
        const overhead = actions.flatMap(action => {
            if (action.type !== 'keyboard_input') return [action];
            if (action.keys.includes('KeyD')) clear = true;
            if (!action.keys.includes('KeyE')) return [action];
            const x = clear ? .5 + 1.5 / (height * aspect) : .5;
            return [{type: 'pointer_input', sample: [x, .5, aspect]}, action];
        });
        const hit = verify(manifest, overhead, expected).variables.focus_point.position;
        assert.ok(Math.abs(hit[0] - 1.5) < .002 && Math.abs(hit[2] + 3) < .002, JSON.stringify(hit));
    }
}
renameSync(source, source + '-offline');
const staged = join(stage, name);
assert.ok(!readdirSync(staged, {recursive: true}).some(path => path.endsWith('.rs')));
const packaged = join(staged, 'project.json');
const trace = join(dir, 'portable.json');
const start = performance.now();
assert.deepEqual(verify(packaged, actions, expected, trace), before);
const records = JSON.parse(readFileSync(trace)).records;
assert.deepEqual(records.filter(r => r.type === 'transition').map(r => r.scene_id),
    ['workshop', 'workshop', 'observatory', 'workshop', 'observatory', 'workshop', 'woodland', 'workshop', 'observatory']);
console.log('Packaged replay and trace export took ' + Math.round(performance.now() - start) + ' ms.');
actions.push({type: 'restart_run'});
hold(2);
mark('fresh', 'woodland', 0);
const fresh = verify(packaged, actions, expected);
assert.deepEqual(fresh.values, {});
assert.deepEqual(fresh.variables, {bag: {items: []}});
assert.deepEqual(before.variables.bag.items, [101, 202]);
console.log(name + ' passed source, staged replay, revisit and restart checks.');
