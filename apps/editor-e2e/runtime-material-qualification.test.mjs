import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, mkdtemp, readFile, realpath, rename, writeFile} from 'node:fs/promises';
import {join, relative} from 'node:path';
import test from 'node:test';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';
import {capture, captureEnvironment, hash, readProbe} from './material-fixture.mjs';
import {writeRuntimeMaterialFixture} from './runtime-material-fixture.mjs';

const exec = promisify(execFile);
const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const bin = process.env.GAME_ENGINE_MATERIAL_TEST_BIN;
const native = process.platform === 'win32' && packageDirectory && root && process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const pointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const toolbar = 'workspace-toolbar button';

test('Independent material values replay identically from source and the staged inventory', {
    skip: root && bin ? false : 'Set GAME_ENGINE_MATERIAL_TEST_BIN and GAME_ENGINE_EDITOR_E2E_ROOT',
}, async () => {
    await mkdir(root, {recursive: true});
    const work = await mkdtemp(join(await realpath(root), 'materials-replay-'));
    const source = await writeRuntimeMaterialFixture(join(work, 'source'));
    const destination = join(work, 'staged');
    await mkdir(destination);
    const options = {cwd: work, env: {...process.env, ENGINE_LOG_DIR: join(work, 'logs')}};
    await exec(join(bin, 'compiler'), ['--stage', source, destination], options);
    const staged = join(destination, 'Runtime Materials', 'project.json');
    const replay = join(work, 'replay.json');
    const observe = async manifest => JSON.parse((await exec(join(bin, 'engine-headless'),
        ['--project', manifest, '--replay', replay], options)).stdout).native_components;
    const actions = [{type: 'command', command: {type: 'start_play'}}, {type: 'tick'},
        {type: 'keyboard_input', keys: ['KeyW']}, {type: 'tick'}, {type: 'keyboard_input', keys: []}, {type: 'tick'}];
    for (const offset of [0, 1, 30, 60, 90, 119, 120, 125]) {
        const steps = offset ? [...actions, {type: 'tick', count: offset}] : actions;
        await writeFile(replay, JSON.stringify({schema_version: 6, actions: steps}));
        const original = await observe(source);
        assert.deepEqual(await observe(staged), original);
        assert.deepEqual(original.materials.map(item => item.key), ['target']);
        assert.ok(Math.abs(original.materials[0].saturation - Math.min(offset / 120, 1)) < .000001);
    }
    await writeFile(replay, JSON.stringify({schema_version: 6, actions: [...actions, {type: 'restart_run'}]}));
    assert.equal((await observe(staged)).materials, undefined);

    const scene = join(work, 'source/assets/scenes/materials.json');
    const invalid = JSON.parse(await readFile(scene, 'utf8'));
    const zone = invalid.entities.find(entity => entity.key === 'zone');
    zone.components.find(component => component.id === 'logic').data.behavior.definition.inputs[0].action = 'missing_action';
    await writeFile(scene, JSON.stringify(invalid));
    const rejected = join(work, 'rejected');
    await mkdir(rejected);
    await assert.rejects(observe(source), /missing_action/);
    await assert.rejects(exec(join(bin, 'compiler'), ['--stage', source, rejected], options), /missing_action/);
});

async function send(pid, image, action, ...args) {
    const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', pointer, String(pid), image, action, ...args.map(String)], {timeout: 7000, windowsHide: true});
    const result = JSON.parse(stdout);
    assert.equal(result.pid, pid);
    return result;
}

function sample(frame) {
    const strip = (x, y) => [-.9, 0, .9].flatMap(dx => readProbe(frame, [x + dx, y, 1], 2).mean);
    return {index: frame.index, target: strip(-1.6, 4.2), control: strip(1.6, 4.2),
        half: strip(-1.6, 1.8), full: strip(1.6, 1.8)};
}

const delta = (a, b) => Math.max(...a.map((v, i) => Math.abs(v - b[i])));
const grayscale = rgb => [0, 3, 6].every(i => {
    const patch = rgb.slice(i, i + 3);
    return Math.min(...patch) > 10 && Math.max(...patch) - Math.min(...patch) <= 3;
});
const environment = frames => ({...captureEnvironment(frames), VK_SCREENSHOT_FRAMES: '0-500', ENGINE_LOG_MODE: 'debug'});

async function exercise(frames, press, pause, resume) {
    let last = -1;
    async function waitFor(probe) {
        const frame = await capture(frames, last, frame => {
            if (frame.width < 320 || frame.height < 240) return false;
            const p = sample(frame);
            return grayscale(p.control) && p.full[0] > p.full[1] + 60 && p.full[4] > p.full[3] + 45 && probe(p);
        });
        last = frame.index;
        return sample(frame);
    }
    const initial = await waitFor(p => grayscale(p.target) && delta(p.target, p.control) <= 3);
    await press();
    const started = await waitFor(p => delta(p.target, p.control) > 8);
    await pause();
    // The screenshot layer may still be writing presentations queued before pause.
    await delay(2000);
    const held = sample(await capture(frames, started.index - 1));
    assert.ok(delta(held.target, held.full) > 10, 'pause occurred during the transition');
    await delay(2100);
    const again = sample(await capture(frames, held.index - 1));
    assert.ok(delta(again.target, held.target) <= 3, 'material was frozen past the unpaused deadline');
    await resume();
    const half = await waitFor(p => delta(p.target, p.half) <= 12);
    const end = await waitFor(p => delta(p.target, p.full) <= 3);
    for (const p of [half, end]) assert.ok(delta(initial.control, p.control) <= 3);
    return {initial, held, half, end};
}

test('Packaged Play and standalone export animate one shared material instance', {
    skip: native ? false : 'Set the standard Windows package, output root and Vulkan capture layer', timeout: 180_000,
}, async () => {
    await mkdir(root, {recursive: true});
    const work = await mkdtemp(join(await realpath(root), 'materials-native-'));
    const source = join(work, 'source');
    const manifest = await writeRuntimeMaterialFixture(source);
    const paths = ['project.json', 'assets/scenes/materials.json', 'assets/models/shared.glb'];
    const fingerprints = async () => Promise.all(paths.map(async path => hash(await readFile(join(source, path)))));
    const before = await fingerprints();
    const frames = join(work, 'editor-frames');
    const destination = join(work, 'export');
    await Promise.all([mkdir(frames), mkdir(destination)]);
    let installed, editor;
    await withEditor('materials', async ({view, pid}) => {
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Runtime Materials")', 'materials workspace');
        await view.resize(1500, 940);
        await view.click(toolbar, {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Play running');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)', 'rendered viewport');
        await view.send('Page.bringToFront').catch(() => undefined);
        const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
        const aperture = await send(pid, image, 'menu-focus');
        await send(pid, image, 'click', Math.round(aperture.width / 2), Math.round(aperture.height / 2));
        editor = await exercise(frames, async () => {
            await send(pid, image, 'route-down');
            try { await delay(120); } finally { await send(pid, image, 'route-up'); }
        }, async () => {
            await view.click(toolbar, {label: 'Pause'});
            await view.waitFor(snapshot + '.then(s => s.paused)', 'paused tween');
        }, async () => {
            await view.click(toolbar, {label: 'Resume'});
        });
        await view.click(toolbar, {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && s)', 'clean authored state');
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false, environment: environment(frames)});
    assert.deepEqual(await fingerprints(), before);
    assert.equal(relative(work, await realpath(source)), 'source');
    await rename(source, join(work, 'offline'));
    const executable = join(installed.path, 'game.exe');
    assert.equal(hash(await readFile(executable)), hash(await readFile(join(packageDirectory, 'release/player/game.exe'))));
    assert.equal(hash(await readFile(join(installed.path, paths[2]))), before[2]);
    const cwd = join(work, 'isolated');
    const playerFrames = join(work, 'player-frames');
    const dirs = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TMP', 'TEMP', 'ENGINE_LOG_DIR'].map(k => [k, join(cwd, k)]));
    await Promise.all([mkdir(playerFrames), ...Object.values(dirs).map(path => mkdir(path, {recursive: true}))]);
    const child = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...dirs, ...environment(playerFrames)}});
    const closed = new Promise(resolve => child.once('exit', resolve));
    const deliver = action => send(child.pid, executable, 'player-route-' + action);
    try {
        await capture(playerFrames, -1);
        await deliver('focus');
        const player = await exercise(playerFrames, async () => {
            await deliver('down');
            try { await delay(120); } finally { await deliver('up'); }
        }, () => deliver('pause'), () => deliver('pause'));
        for (const stage of ['initial', 'end']) assert.ok(delta(editor[stage].target, player[stage].target) <= 12);
        await deliver('restart');
        const restarted = await capture(playerFrames, player.end.index, frame => {
            const p = sample(frame);
            return grayscale(p.target) && delta(p.target, player.initial.target) <= 3 && delta(p.full, player.initial.full) <= 3;
        });
        player.restarted = sample(restarted);
        await writeFile(join(work, 'report.json'), JSON.stringify({editor, player}, null, 2));
        await deliver('close');
        assert.equal(await Promise.race([closed, delay(15000, 'timeout', {ref: false})]), 0);
    } finally {
        if (child.exitCode === null && child.pid) child.kill();
    }
});
