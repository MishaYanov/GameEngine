import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, mkdtemp, readFile, realpath, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';
import {capture, captureEnvironment, hash, readProbe} from './material-fixture.mjs';
import {addLocalEffects, masked} from './local-effects-fixture.mjs';
import {writeRuntimeMaterialFixture} from './runtime-material-fixture.mjs';

const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const native = process.platform === 'win32' && packageDirectory && root && process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const toolbar = 'workspace-toolbar button';
const pointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));

async function authorGrade(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information\u2026'});
    const inspector = 'dialog[open] editor-scene-environment-inspector';
    await view.waitFor(`!!document.querySelector('${inspector}')`, 'Scene environment');
    const field = name => `[...document.querySelectorAll('${inspector} input')].find(input =>
        input.getAttribute('aria-label') === ${JSON.stringify(name)} ||
        input.closest('label')?.firstChild?.textContent.trim() === ${JSON.stringify(name)})`;
    for (const [name, value] of [['Saturation', 0], ['Vignette', .3], ['Bloom intensity', .2], ['Bloom threshold', .25]]) {
        await view.waitFor(`!!(${field(name)}) && !(${field(name)}).disabled`, name);
        await view.evaluate(`(${field(name)}).dataset.gradeField = ${JSON.stringify(name)}`);
        const selector = `${inspector} input[data-grade-field="${name}"]`;
        await view.fill(selector, String(value));
        assert.equal(await view.evaluate(`(${field(name)}).value`), String(value), name);
    }
    await view.click(inspector + ' button', {label: 'Apply Post-processing'});
    await view.waitFor(snapshot + '.then(s => s.document.environment.post_process?.saturation === 0)', 'grayscale grade');
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
    await view.waitFor('!document.querySelector("dialog[open] editor-scene-environment-inspector")', 'apply scene settings');
}

function patches(frame) {
    return [.7, 1.6, 2.5].map(x => readProbe(frame, [x, 1.8, 1], 3).mean);
}

function graded(frame) {
    if (frame.width < 320 || frame.height < 240) return false;
    const rgb = patches(frame);
    return rgb.every(p => Math.max(...p) - Math.min(...p) <= 3 && p[0] > 15)
        && rgb[1][0] > rgb[0][0] + 10 && rgb[0][0] > rgb[2][0] + 8;
}

for (const local of [false, true]) {
    test(local ? 'Local saturation masks match the Player with the source offline'
        : 'HDR grade is authored before export and reproduced with the source offline', {
        skip: native ? false : 'Set a Windows package, output root and Vulkan screenshot layer', timeout: 120_000,
    }, async () => {
        await mkdir(root, {recursive: true});
        const work = await mkdtemp(join(await realpath(root), 'hdr-'));
        const source = join(work, 'source');
        const manifest = await writeRuntimeMaterialFixture(source);
        const scene = join(source, 'assets/scenes/materials.json');
        const data = JSON.parse(await readFile(scene, 'utf8'));
        data.environment.lighting = {exposure: {mode: 'manual', compensation_ev: 0}};
        await writeFile(scene, JSON.stringify(data));
        if (local) await addLocalEffects(source);
        const matches = frame => graded(frame) && (!local || masked(frame));
        const frames = join(work, 'editor');
        const destination = join(work, 'export');
        const playerFrames = join(work, 'player');
        await Promise.all([frames, destination, playerFrames].map(dir => mkdir(dir)));
        let installed, reference;
        await withEditor('hdr', async ({view}) => {
            await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
            await view.evaluate('location.replace("/editor"); true');
            await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Runtime Materials")', 'HDR workspace');
            await view.resize(1580, 920);
            await authorGrade(view);
            await view.click(toolbar, {label: 'Save All'});
            await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty))', 'saved grade');
            assert.equal(JSON.parse(await readFile(scene, 'utf8')).environment.post_process.saturation, 0);
            await view.click(toolbar, {label: 'Play'});
            await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'HDR play');
            // Skip queued edit and resize frames while the Play viewport takes over.
            const transition = await capture(frames, -1, matches);
            reference = patches(await capture(frames, transition.index + 1, matches));
            await view.click(toolbar, {label: 'Stop'});
            const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && s)', 'finished playing');
            const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
            installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        }, {openSample: false, environment: {...captureEnvironment(frames), VK_SCREENSHOT_FRAMES: '0-350'}});
        await rename(source, join(work, 'offline'));
        const exe = join(installed.path, 'game.exe');
        assert.equal(hash(await readFile(exe)), hash(await readFile(join(packageDirectory, 'release/player/game.exe'))));
        const cwd = join(work, 'isolated');
        const dirs = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TMP', 'TEMP', 'ENGINE_LOG_DIR'].map(k => [k, join(cwd, k)]));
        await Promise.all(Object.values(dirs).map(path => mkdir(path, {recursive: true})));
        const player = spawn(exe, [], {cwd, windowsHide: true, stdio: 'ignore',
            env: {...process.env, ...dirs, ...captureEnvironment(playerFrames)}});
        const closed = new Promise(resolve => player.once('exit', resolve));
        try {
            const result = patches(await capture(playerFrames, -1, matches));
            assert.ok(result.flat().every((v, i) => Math.abs(v - reference.flat()[i]) <= 8));
            await writeFile(join(work, 'report.json'), JSON.stringify({reference, result}));
            await promisify(execFile)(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
                ['-B', pointer, String(player.pid), exe, 'player-route-close'], {timeout: 6500, windowsHide: true});
            assert.equal(await closed, 0);
        } finally {
            if (player.exitCode === null && player.pid) player.kill();
        }
    });
}
