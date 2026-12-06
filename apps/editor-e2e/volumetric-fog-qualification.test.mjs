import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const inspector = 'editor-scene-environment-inspector';
const sceneId = 'fog-gallery';
const panel = 'Fog Gallery Qualification';
const hudId = 'd8030d74-5624-455a-a89c-c193bbb998e4';
const hudPath = 'ui/fog-control.ui.json';
const hudAnchor = [.12, .15];
const eye = [0, 2.2, 4];
const vFov = .85;
const samples = {near: [-1, 2.3, -1], far: [2.7, 2.3, -12], foregroundEdge: [-.73, 2.3, -1]};
const execute = promisify(execFile);

test('Volumetric fog stops at opaque depth and matches an independent Player', {
    skip: configured ? false : 'Set the Windows Editor package, output directory and Vulkan screenshot layer',
    timeout: 180_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'volumetric-fog-'));
    const source = join(evidence, 'source');
    const manifest = await fixture(source);
    const frames = join(evidence, 'editor-frames');
    const destination = join(evidence, 'export');
    await Promise.all([mkdir(frames), mkdir(destination)]);
    const results = {};
    let installed;

    await withEditor('volumetric-authoring', async ({view}) => {
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(panel)})`, 'fog workspace');
        await view.resize(1540, 900);
        results.baseline = await renderEditor(view, frames, evidence, 'baseline', 0);

        await fog(view, 'low', 0);
        results.vacuum = await renderEditor(view, frames, evidence, 'zero-density', 0);
        assert.ok(difference(results.baseline.near, results.vacuum.near) <= 4);
        assert.ok(difference(results.baseline.far, results.vacuum.far) <= 4);

        await fog(view, 'low', .085);
        results.low = await renderEditor(view, frames, evidence, 'quality-low', 1);
        await fog(view, 'high', .085);
        results.high = await renderEditor(view, frames, evidence, 'quality-high', 1);
        await view.resize(1380, 900);
        results.resized = await renderEditor(view, frames, evidence, 'quality-high-resized', 1);
        assertFogDepth(results.baseline, results.high);
        assertFogDepth(results.baseline, results.low);
        assertFogDepth(results.baseline, results.resized);
        for (const result of Object.values(results)) assert.ok(difference(results.baseline.hud, result.hud) <= 3);
        assert.ok(difference(results.low.near, results.high.near) < 18, 'Both step counts preserve opaque silhouettes');

        await information(view);
        await field(view, 'Fog mode', 'analytic', 'select');
        await view.click(`${inspector} button`, {label: 'Use Analytic Fog'});
        await view.waitFor(snapshot + '.then(s => !s.document.environment.volumetric_fog)', 'cleared volumetric profile');
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        results.disabled = await renderEditor(view, frames, evidence, 'disabled', 0);
        assert.ok(difference(results.baseline.far, results.disabled.far) <= 4, 'Disabling volumetrics restores the authored baseline');
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => s.document.environment.volumetric_fog?.quality === "high")', 'Undo restored high quality fog');

        await view.click('workspace-toolbar button', {label: 'Save All'});
        const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved volumetric profile');
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")', 'Save All acknowledgment');
        assert.deepEqual(JSON.parse(await readFile(join(source, `assets/scenes/${sceneId}.json`), 'utf8')).environment.volumetric_fog,
            saved.document.environment.volumetric_fog);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: saved.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false, environment: captureEnvironment(frames)});

    await rename(source, join(evidence, 'source-unavailable'));
    results.player = await renderPlayer(installed.path, evidence);
    assertFogDepth(results.baseline, results.player);
    for (const key of ['near', 'far', 'foregroundEdge', 'hud']) {
        assert.ok(difference(results.high[key], results.player[key]) < 16, `Editor Play and Player agree at ${key}`);
    }
    await writeFile(join(evidence, 'volumetric-fog-report.json'), JSON.stringify(results, null, 2) + '\n');
    console.log('Volumetric fog qualification evidence: ' + evidence);
});

async function fixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'models', 'ui'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const hud = Buffer.from(JSON.stringify({schema_version: 1, reference_size: [1920, 1080], widgets: [{
        id: 'fog-readout', label: 'Fog control swatch', kind: 'panel', anchor: hudAnchor, pivot: [.5, .5],
        offset: [0, 0], size: [150, 94], color: [.05, .79, .21, 1],
    }]}));
    const catalog = {schema_version: 1, assets: [{id: hudId, path: hudPath, kind: 'ui_document', revision: 1,
        bytes: hud.length, fingerprint: digest(hud)}]};
    const object = (key, position, scale) => ({key, name: key, active: true,
        transform: {position, rotation: [0, 0, 0], scale}, components: [{id: 'mesh', schema_version: 1,
            enabled: true, data: {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: [.02, .02, .02, 1]}}}]});
    const scene = {schema_version: 8, camera: {position: eye, yaw: 0, pitch: 0, vertical_fov: vFov, near: .1, far: 45},
        bindings: {}, environment: {ambient_linear: [.15, .15, .15], lighting: {exposure: {mode: 'manual', compensation_ev: 0}}},
        lights: [{key: 'sun', name: 'Sun', kind: 'directional', position: [0, 0, 0], direction: [.35, -.9, -.3],
            color: [1, .94, .84], intensity: 8.0, range: 20}],
        entities: [object('near-slat', [-1.325, 2.3, -1.08], [1.35, 4.6, .16]),
            object('far-opaque-wall', [1.5, 2.6, -12.08], [9, 5.5, .16]),
            object('gallery-floor', [0, -.12, -3], [12, .24, 20])],
    };
    const manifest = join(root, 'project.json');
    const assetPath = `scenes/${sceneId}.json`;
    await Promise.all([
        writeFile(join(assets, 'models/cube.glb'), cube), writeFile(join(assets, hudPath), hud),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify(catalog)),
        writeFile(join(assets, assetPath), JSON.stringify(scene)),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: panel, fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: sceneId, behaviors: [], scenes: [{id: sceneId, asset_path: assetPath}], game_hud: hudId})),
    ]);
    return manifest;
}

async function information(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.waitFor(`!!document.querySelector('dialog[open] ${inspector}')`, 'Atmospheric Fog controls');
}

async function field(view, label, value, tag = 'input') {
    const query = `[...document.querySelectorAll('${inspector} ${tag}')].find(control =>
        control.closest('label')?.firstChild?.textContent?.trim() === ${JSON.stringify(label)} && !control.matches(':disabled'))`;
    await view.waitFor(`!!(${query})`, label);
    if (tag === 'select') {
        assert.equal(await view.evaluate(`(() => {const control=${query}; control.value=${JSON.stringify(value)};
            control.dispatchEvent(new Event('input',{bubbles:true}));
            control.dispatchEvent(new Event('change',{bubbles:true})); return control.value;})()`), value);
    } else {
        await view.evaluate(`(${query}).dataset.atmosphereField = ${JSON.stringify(label)}`);
        await view.fill(`${inspector} input[data-atmosphere-field=${JSON.stringify(label)}]`, String(value));
    }
}

async function fog(view, quality, density) {
    await information(view);
    await field(view, 'Fog mode', 'volumetric', 'select');
    for (const [label, value] of [['Tint red', .6], ['Tint green', .78], ['Tint blue', .9],
        ['Density (per metre)', density], ['Height falloff (per metre)', 0], ['Base height (m)', 0],
        ['Start distance (m)', .1], ['End distance (m)', 36], ['Scattering intensity', 1], ['Phase anisotropy', 0]]) {
        await field(view, label, value);
    }
    await field(view, 'Volumetric quality', quality, 'select');
    await view.click(`${inspector} button`, {label: 'Apply Volumetric Fog'});
    await view.waitFor(snapshot + `.then(s => s.document.environment.volumetric_fog?.quality === ${JSON.stringify(quality)} &&
        Math.abs(s.document.environment.volumetric_fog.density - ${density}) < 1e-6)`, 'authored volumetric profile');
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
}

function captureEnvironment(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-150'};
}

async function frameIndices(directory) {
    return (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name)).map(name => Number.parseInt(name, 10)).sort((a, b) => a - b);
}

async function capture(directory, after) {
    const until = Date.now() + 10_000;
    while (Date.now() < until) {
        for (const index of (await frameIndices(directory)).filter(index => index > after).reverse()) {
            const bytes = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const [width, height] = [Number(header[1]), Number(header[2])];
            if (width < 320 || height < 240 || bytes.length !== header[0].length + width * height * 3) continue;
            const frame = {index, width, height, bytes, pixels: bytes.subarray(header[0].length)};
            const hud = pixel(frame, (width - Math.min(width, height * 3)) / 2 + Math.min(width, height * 3) * hudAnchor[0], height * hudAnchor[1]);
            if (hud.mean[1] > hud.mean[0] + 55 && hud.mean[1] > hud.mean[2] + 40) return {...frame, hud};
        }
        await delay(30);
    }
    throw new Error('Game frame with the original HUD was not captured');
}

async function renderEditor(view, frames, evidence, label, dispatches) {
    const previous = (await frameIndices(frames)).at(-1) ?? -1;
    await view.click('workspace-toolbar button', {label: 'Play'});
    const result = await measure(await capture(frames, previous), evidence, label);
    const status = await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status")' +
        `.then(s => s.visible && !s.error && s.atmosphere_dispatches === ${dispatches} && s)`, `${label} atmosphere dispatch count`);
    if (dispatches) assert.ok(status.atmosphere_resolution.every(side => side > 0));
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Play stopped');
    return {...result, atmosphere: {dispatches: status.atmosphere_dispatches, resolution: status.atmosphere_resolution}};
}

async function renderPlayer(installation, evidence) {
    const executable = join(installation, 'game.exe');
    assert.equal(digest(await readFile(executable)), digest(await readFile(join(packageDirectory, 'release/player/game.exe'))));
    const cwd = join(evidence, 'independent-player');
    const frames = join(evidence, 'player-frames');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const child = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore', env: {...process.env, ...paths, ...captureEnvironment(frames)}});
    const exited = new Promise(resolve => { child.once('error', error => resolve({error})); child.once('exit', code => resolve({code})); });
    try {
        const result = await measure(await capture(frames, -1), evidence, 'standalone-player');
        const pointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
        const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', pointer, String(child.pid), executable, 'player-route-close'], {timeout: 6500, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
        assert.deepEqual(await Promise.race([exited, delay(24000, {timeout: true}, {ref: false})]), {code: 0});
        return result;
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
    }
}

async function measure(frame, evidence, label) {
    const result = {width: frame.width, height: frame.height, index: frame.index, hud: frame.hud};
    for (const [name, [x, y, z]] of Object.entries(samples)) {
        const focal = frame.height / (2 * Math.tan(vFov / 2) * (eye[2] - z));
        result[name] = pixel(frame, frame.width / 2 + x * focal, frame.height / 2 - (y - eye[1]) * focal);
    }
    await Promise.all([writeFile(join(evidence, `${label}.ppm`), frame.bytes),
        writeFile(join(evidence, `${label}.json`), JSON.stringify(result, null, 2) + '\n')]);
    return result;
}

function pixel(frame, x, y) {
    const column = Math.round(x), row = Math.round(y);
    const channels = [0, 0, 0];
    for (let offsetY = -3; offsetY <= 3; offsetY++) {
        for (let offsetX = -3; offsetX <= 3; offsetX++) {
            const index = 3 * ((row + offsetY) * frame.width + column + offsetX);
            for (let channel = 0; channel < 3; channel++) channels[channel] += frame.pixels[index + channel];
        }
    }
    const mean = channels.map(value => value / 49);
    return {column, row, mean, luma: mean[0] * .2126 + mean[1] * .7152 + mean[2] * .0722};
}

function difference(a, b) { return Math.max(...a.mean.map((value, index) => Math.abs(value - b.mean[index]))); }
function digest(bytes) { return createHash('sha256').update(bytes).digest('hex'); }

function assertFogDepth(baseline, result) {
    const nearChange = result.near.luma - baseline.near.luma;
    const farChange = result.far.luma - baseline.far.luma;
    assert.ok(farChange > 10, `Distant volume contributes visible scattering (${farChange})`);
    assert.ok(farChange > nearChange + 8, `Near opaque depth limits the path through the medium (${nearChange} vs ${farChange})`);
    assert.ok(difference(result.near, result.foregroundEdge) < 18, 'The depth-aware resolve preserves the near slat silhouette');
}
