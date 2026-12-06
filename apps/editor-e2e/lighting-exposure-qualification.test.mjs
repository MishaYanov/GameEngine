import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash, randomUUID} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, stat, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const execute = promisify(execFile);
const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewportState = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const sceneId = 'lighting-court';
const inspector = 'editor-scene-environment-inspector';
const camera = {position: [0, 5.8, 13], yaw: 0, pitch: -.29, vertical_fov: .84, near: .1, far: 90};
const lightingPatches = {
    spotShadow: [-3, .001, .3], spotLit: [-4.2, .001, .3],
    pointShadow: [3, .001, .3], pointLit: [4.2, .001, .3],
    cornerA: [-.9, .001, 1.2], cornerB: [0, .001, .6], cornerC: [.9, .001, 1.2],
    exposure: [0, .001, 2.65],
};
const hudAnchor = [.12, .15];
const gridBounds = {min: [-5, -1, -4], max: [5, 3.5, 5], dimensions: [4, 3, 4]};

test('Native local shadows, diffuse probe revisions, and exposure agree with the installed Player', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 300_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'lighting-exposure-'));
    const source = join(evidence, 'source');
    const editorFrames = join(evidence, 'editor-frames');
    const {manifest, hudId} = await writeFixture(source);
    const assetRoot = join(source, 'assets');
    const destination = join(evidence, 'export');
    await Promise.all([mkdir(editorFrames), mkdir(destination)]);

    let installed, firstGrid, finalGrid, manualHigh;
    const samples = {};
    await withEditor('lighting-exposure-authoring', async ({view}) => {
        await openProject(view, manifest);
        samples.legacy = await renderEditor(view, editorFrames, evidence, 'legacy-no-local-shadow');
        await chooseLight(view, 'Spot key light', 'spot-key');
        samples.spot = await renderEditor(view, editorFrames, evidence, 'spot-local-shadow');
        await chooseLight(view, 'Point key light', 'point-key');
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => s.document.environment.lighting?.local_shadow_light === "spot-key")',
            'Undo restores the selected Spot light');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(snapshot + '.then(s => s.document.environment.lighting?.local_shadow_light === "point-key")',
            'Redo restores the selected Point light');
        samples.point = await renderEditor(view, editorFrames, evidence, 'point-local-shadow');

        assertSelectiveShadow(samples.legacy, samples.spot, 'spotShadow', 'spotLit', 'pointShadow');
        assertSelectiveShadow(samples.legacy, samples.point, 'pointShadow', 'pointLit', 'spotShadow');
        firstGrid = await bakeGrid(view, assetRoot);
        samples.probes = await renderEditor(view, editorFrames, evidence, 'point-with-baked-probes');
        const changed = ['cornerA', 'cornerB', 'cornerC'].map(key => difference(samples.point[key], samples.probes[key]));
        assert.ok(Math.max(...changed) > 4, `The baked irradiance changes an indirectly lit surface: ${changed}`);

        await openInformation(view);
        await field(view, 'Ambient red', .31);
        await view.click(`${inspector} button`, {label: 'Apply Environment'});
        await view.waitFor(snapshot + '.then(s => Math.abs(s.document.environment.ambient_linear[0] - .31) < 1e-6)',
            'changed probe bake source');
        await closeInformation(view);
        const stale = await saveAll(view);
        const before = await readdir(destination);
        const refused = await view.evaluate('window.__TAURI_INTERNALS__.invoke("editor_prepare_project_build",' +
            JSON.stringify({expectedRevision: stale.revision, destination}) + ').then(() => null, error => String(error))');
        assert.match(refused, /diffuse probe grid is stale/i);
        assert.deepEqual(await readdir(destination), before, 'A stale grid cannot publish an export');
        finalGrid = await bakeGrid(view, assetRoot);
        assert.notEqual(finalGrid.id, firstGrid.id);
        assert.notEqual(finalGrid.sourceFingerprint, firstGrid.sourceFingerprint);

        await setExposure(view, 'manual', -1);
        samples.manualLow = await renderEditor(view, editorFrames, evidence, 'manual-minus-one');
        await setExposure(view, 'manual', 1);
        samples.manualHigh = manualHigh = await renderEditor(view, editorFrames, evidence, 'manual-plus-one');
        assert.ok(samples.manualHigh.exposure.luminance > samples.manualLow.exposure.luminance + 18,
            'Two stops of manual exposure brighten the rendered surface');

        await setExposure(view, 'adaptive', -1, {min: -1, max: 1, brighten: .55, darken: .8});
        const adaptive = await renderEditor(view, editorFrames, evidence, 'adaptive', 1400);
        samples.adaptiveStart = adaptive.first;
        samples.adaptiveLater = adaptive.later;
        assert.ok(adaptive.later.exposure.luminance > adaptive.first.exposure.luminance + 6,
            'Adaptive exposure visibly increases after its initial dark setting');
        assert.ok(adaptive.later.exposure.luminance <= samples.manualHigh.exposure.luminance + 5 &&
            adaptive.first.exposure.luminance >= samples.manualLow.exposure.luminance - 5,
            'The adaptive samples remain inside the authored exposure range');
        for (const [name, measured] of Object.entries(samples)) assertHud(samples.legacy, measured, name);

        await setExposure(view, 'manual', 1);
        const current = await saveAll(view);
        assert.equal(current.document.environment.lighting.probe_grid, finalGrid.id);
        const persisted = JSON.parse(await readFile(join(assetRoot, `scenes/${sceneId}.json`), 'utf8'));
        assert.deepEqual(persisted.environment.lighting, current.document.environment.lighting);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: current.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false, environment: captureEnvironment(editorFrames)});

    const exportAssets = join(installed.path, 'assets');
    const records = await catalog(exportAssets);
    assert.deepEqual(records.filter(asset => asset.kind === 'probe_grid').map(asset => asset.id), [finalGrid.id]);
    assert.equal(hash(await readFile(join(exportAssets, finalGrid.path))), finalGrid.fingerprint);
    assert.ok(records.some(asset => asset.kind === 'ui_document' && asset.id === hudId));
    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));
    const player = await renderPlayer(installed.path, evidence);
    assertHud(manualHigh, player, 'installed Player');
    for (const key of Object.keys(lightingPatches)) {
        assert.ok(difference(manualHigh[key], player[key]) < 13, `Editor Play and installed Player agree at ${key}`);
    }
    await writeFile(join(evidence, 'lighting-exposure-report.json'), JSON.stringify({
        firstGrid, finalGrid, samples, player, exportPath: installed.path,
    }, null, 2) + '\n');
    console.log('Lighting and exposure qualification evidence: ' + evidence);
});

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'models', 'ui'].map(path => mkdir(join(assets, path), {recursive: true})));
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const hudId = randomUUID();
    const hudPath = 'ui/exposure-control.ui.json';
    const hud = Buffer.from(JSON.stringify({schema_version: 1, reference_size: [1920, 1080], widgets: [{
        id: 'exposure-control', label: 'Exposure control swatch', kind: 'panel', anchor: hudAnchor,
        pivot: [.5, .5], offset: [0, 0], size: [160, 96], color: [.05, .79, .21, 1],
    }]}));
    const catalog = {schema_version: 1, assets: [{id: hudId, path: hudPath, kind: 'ui_document',
        revision: 1, bytes: hud.length, fingerprint: hash(hud)}]};
    const manifest = join(root, 'project.json');
    const assetPath = `scenes/${sceneId}.json`;
    const entities = [
        cubeEntity('court-floor', [0, -.25, 0], [14, .5, 13], [.48, .48, .48, 1]),
        cubeEntity('spot-occluder', [-3, .75, -1.2], [.8, 1.5, .52], [.35, .35, .35, 1]),
        cubeEntity('point-occluder', [3, .75, -1.2], [.8, 1.5, .52], [.35, .35, .35, 1]),
        cubeEntity('colored-bounce', [0, 1, -2.45], [1.9, 2, .3], [.88, .055, .035, 1]),
        cubeEntity('recess-back', [0, 1.2, -3.9], [3.2, 2.4, .25], [.55, .5, .45, 1]),
    ];
    const makeLight = (key, name, kind, x) => ({key, name, kind, position: [x, 2.4, -2.7],
        direction: [0, -.75, 1], color: [1, 1, 1], intensity: 7, range: 6,
        ...(kind === 'spot' ? {spot: {inner_degrees: 36, outer_degrees: 48}} : {})});
    const lights = [makeLight('spot-key', 'Spot key light', 'spot', -3),
        makeLight('point-key', 'Point key light', 'point', 3)];
    await Promise.all([
        writeFile(join(assets, 'models/cube.glb'), cube),
        writeFile(join(assets, hudPath), hud),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify(catalog)),
        writeFile(join(assets, assetPath), JSON.stringify({schema_version: 8, bindings: {}, camera,
            environment: {ambient_linear: [.18, .18, .18], sky_exposure_ev: 0}, lights, entities})),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: 'Lighting Court Qualification', fixed_hz: 60,
            max_catchup_steps: 8, startup_scene_id: sceneId, behaviors: [], scenes: [{id: sceneId, asset_path: assetPath}],
            game_hud: hudId})),
    ]);
    return {manifest, hudId};
}

function cubeEntity(key, position, scale, tint) {
    return {key, name: key, active: true, transform: {position, rotation: [0, 0, 0], scale},
        components: [{id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer',
            model_path: 'models/cube.glb', mesh_index: 0, material: {base_color_factor: tint}}}]};
}

async function openProject(view, manifest) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Lighting Court Qualification")',
        'native lighting workspace');
    await view.resize(1580, 920);
}

async function openInformation(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.waitFor(`!!document.querySelector('dialog[open] ${inspector}')`, 'Scene lighting controls');
}

async function closeInformation(view) {
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
    await view.waitFor('!document.querySelector("dialog[open]")', 'Scene Information closed');
}

async function chooseLight(view, name, key) {
    await openInformation(view);
    const picker = `${inspector} editor-search-picker input[placeholder="Find a Point or Spot Light…"]`;
    await view.fill(picker, name);
    await view.waitFor(`[...document.querySelectorAll('${inspector} editor-search-picker [role="option"][aria-selected="true"]')]
        .some(option => option.textContent.includes(${JSON.stringify(name)}))`, name);
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await applyLighting(view, `s.document.environment.lighting?.local_shadow_light === ${JSON.stringify(key)}`, name);
    await closeInformation(view);
}

async function field(view, label, value, tag = 'input') {
    const selector = `[...document.querySelectorAll('${inspector} ${tag}')].find(control => {
        const text = control.closest('label')?.firstChild?.textContent?.trim();
        return text === ${JSON.stringify(label)} && !control.matches(':disabled');
    })`;
    await view.waitFor(`!!(${selector})`, label);
    if (tag === 'select') {
        assert.equal(await view.evaluate(`(() => {
            const control = ${selector};
            control.value = ${JSON.stringify(value)};
            control.dispatchEvent(new Event('input', {bubbles: true}));
            control.dispatchEvent(new Event('change', {bubbles: true}));
            return control.value;
        })()`), value);
        return;
    }
    await view.evaluate(`(${selector}).dataset.lightingTestField = ${JSON.stringify(label)}`);
    await view.fill(`${inspector} input[data-lighting-test-field=${JSON.stringify(label)}]`, String(value));
}

async function applyLighting(view, predicate, label) {
    await view.click(`${inspector} button`, {label: 'Apply Lighting'});
    await view.waitFor(snapshot + `.then(s => ${predicate})`, `saved lighting: ${label}`);
}

async function saveAll(view) {
    await view.click('workspace-toolbar button', {label: 'Save All'});
    const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty) && s)',
        'saved lighting and scene');
    await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")',
        'Save All acknowledgment');
    return saved;
}

async function bakeGrid(view, root) {
    await openInformation(view);
    const before = await view.invoke('editor_snapshot');
    const old = new Set((await catalog(root)).map(record => record.id));
    const details = `${inspector} editor-scene-probe-baker details`;
    if (!await view.evaluate(`document.querySelector(${JSON.stringify(details)})?.open`)) await view.click(`${details} summary`);
    for (const [index, axis] of ['X', 'Y', 'Z'].entries()) {
        await field(view, 'Minimum ' + axis, gridBounds.min[index]);
        await field(view, 'Maximum ' + axis, gridBounds.max[index]);
        await field(view, 'Samples ' + axis, gridBounds.dimensions[index]);
    }
    await view.click(`${details} button`, {label: 'Bake Probe Grid'});
    await view.waitFor(`document.querySelector('${inspector} editor-scene-probe-baker')?.textContent.includes('Baked 48 probes. Apply Lighting to use the grid.')`,
        'immutable diffuse probe grid published');
    const staged = await view.invoke('editor_snapshot');
    assert.equal(staged.revision, before.revision, 'Baking alone leaves the document revision unchanged');
    assert.equal(staged.document.environment.lighting?.probe_grid, before.document.environment.lighting?.probe_grid);
    const records = (await catalog(root)).filter(asset => asset.kind === 'probe_grid' && !old.has(asset.id));
    assert.equal(records.length, 1);
    const record = records[0];
    const binary = await readFile(join(root, record.path));
    assert.ok(record.path.endsWith('.probe-grid'));
    assert.equal(binary.length, record.bytes);
    assert.equal(hash(binary), record.fingerprint);
    assert.equal(binary.toString('ascii', 0, 4), 'GEPR');
    assert.equal(binary.readUInt16LE(4), 1);
    assert.deepEqual([...binary.subarray(6, 9)], gridBounds.dimensions);
    assert.deepEqual([...gridBounds.min, ...gridBounds.max], Array.from({length: 6}, (_, i) => binary.readFloatLE(9 + i * 4)));
    assert.equal(binary.length, 65 + 48 * 12);
    const irradiance = Array.from({length: 48 * 3}, (_, i) => binary.readFloatLE(65 + i * 4));
    assert.ok(irradiance.every(value => Number.isFinite(value) && value >= 0 && value <= 64));
    assert.ok(Math.max(...irradiance) > Math.min(...irradiance) + .015, 'Direct visibility and bounce vary across probes');
    await applyLighting(view, `s.document.environment.lighting?.probe_grid === ${JSON.stringify(record.id)}`, 'diffuse grid');
    await closeInformation(view);
    return {...record, sourceFingerprint: binary.toString('hex', 33, 65)};
}

async function setExposure(view, mode, ev, settings) {
    await openInformation(view);
    await field(view, 'Exposure mode', mode, 'select');
    await field(view, 'Exposure compensation (EV)', ev);
    if (settings) {
        await field(view, 'Minimum exposure (EV)', settings.min);
        await field(view, 'Maximum exposure (EV)', settings.max);
        await field(view, 'Brightening time (seconds)', settings.brighten);
        await field(view, 'Darkening time (seconds)', settings.darken);
    }
    await applyLighting(view, `s.document.environment.lighting?.exposure?.mode === ${JSON.stringify(mode)} &&
        s.document.environment.lighting.exposure.compensation_ev === ${ev}`, `${mode} ${ev} EV`);
    await closeInformation(view);
}

function captureEnvironment(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-360'};
}

async function frameIndices(directory) {
    return (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name)).map(name => parseInt(name, 10)).sort((a, b) => a - b);
}

// The authored HUD excludes Scene frames even if their swapchain extent matches Game.
async function capture(directory, after, {first = false, notBefore = 0} = {}) {
    const deadline = Date.now() + 12_000;
    while (Date.now() < deadline) {
        const indices = (await frameIndices(directory)).filter(index => index > after);
        if (!first) indices.reverse();
        for (const index of indices) {
            const path = join(directory, `${index}.ppm`);
            const writtenAt = (await stat(path)).mtimeMs;
            if (writtenAt < notBefore) continue;
            const bytes = await readFile(path);
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]), height = Number(header[2]);
            if (width < 320 || height < 240 || bytes.length !== header[0].length + width * height * 3) continue;
            const frame = {index, width, height, writtenAt, bytes, pixels: bytes.subarray(header[0].length)};
            const {mean} = hudSample(frame);
            if (mean[1] > mean[0] + 55 && mean[1] > mean[2] + 40) return frame;
        }
        await delay(35);
    }
    throw new Error('No complete Game frame with the authored HUD in ' + directory);
}

async function renderEditor(view, frames, evidence, label, settleMs = 0) {
    const after = (await frameIndices(frames)).at(-1) ?? -1;
    await view.click('workspace-toolbar button', {label: 'Play'});
    const initialFrame = settleMs ? await capture(frames, after, {first: true}) : null;
    await view.waitFor(viewportState + '.then(s => s.settings.view === "game")', 'Editor Game surface');
    let result;
    if (initialFrame) {
        const first = await measure(evidence, label + '-early', initialFrame);
        const notBefore = initialFrame.writtenAt + settleMs;
        await delay(Math.max(0, notBefore - Date.now()));
        const later = await measure(evidence, label + '-settled', await capture(frames, initialFrame.index, {notBefore}));
        result = {first, later};
    } else {
        result = await measure(evidence, label, await capture(frames, after));
    }
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Editor Play stopped');
    await view.waitFor(viewportState + '.then(s => s.settings.view === "scene")', 'Editor Scene surface');
    return result;
}

async function renderPlayer(installation, evidence) {
    const exe = join(installation, 'game.exe');
    assert.equal(hash(await readFile(exe)), hash(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const cwd = join(evidence, 'independent-player');
    const frames = join(evidence, 'player-frames');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const player = spawn(exe, [], {cwd, windowsHide: true, stdio: 'ignore', env: {...process.env, ...paths, ...captureEnvironment(frames)}});
    const exited = new Promise(resolve => {
        player.once('error', error => resolve({error}));
        player.once('exit', code => resolve({code}));
    });
    try {
        const result = await measure(evidence, 'standalone-player', await capture(frames, -1));
        const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', nativePointer, String(player.pid), exe, 'player-route-close'], {timeout: 6500, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, player.pid);
        assert.deepEqual(await Promise.race([exited, delay(24_000, {timeout: true}, {ref: false})]), {code: 0});
        return result;
    } finally {
        if (player.exitCode === null && player.pid !== undefined) player.kill();
        await Promise.race([exited, delay(1500)]);
    }
}

async function measure(evidence, label, frame) {
    const result = {index: frame.index, width: frame.width, height: frame.height, writtenAt: frame.writtenAt, hud: hudSample(frame),
        ...Object.fromEntries(Object.entries(lightingPatches).map(([key, point]) => [key, worldSample(frame, point)]))};
    await Promise.all([writeFile(join(evidence, `${label}.ppm`), frame.bytes),
        writeFile(join(evidence, `${label}.json`), JSON.stringify(result, null, 2) + '\n')]);
    return result;
}

function hudSample(frame) {
    const contentWidth = Math.min(frame.width, frame.height * 3);
    return pixelSample(frame, (frame.width - contentWidth) / 2 + contentWidth * hudAnchor[0], frame.height * hudAnchor[1]);
}

function worldSample(frame, [x, y, z]) {
    const [cx, cy, cz] = camera.position;
    const s = Math.sin(camera.pitch), c = Math.cos(camera.pitch);
    const focal = frame.height / (2 * Math.tan(camera.vertical_fov / 2) * ((y - cy) * s - (z - cz) * c));
    return pixelSample(frame, frame.width / 2 + (x - cx) * focal, frame.height / 2 - ((y - cy) * c + (z - cz) * s) * focal);
}

function pixelSample(frame, x, y) {
    const column = Math.round(x), row = Math.round(y), radius = 3;
    assert.ok(column >= radius && column < frame.width - radius && row >= radius && row < frame.height - radius);
    const rgb = [0, 0, 0];
    for (let dy = -radius; dy <= radius; dy++) {
        for (let dx = -radius; dx <= radius; dx++) {
            const index = ((row + dy) * frame.width + column + dx) * 3;
            rgb[0] += frame.pixels[index];
            rgb[1] += frame.pixels[index + 1];
            rgb[2] += frame.pixels[index + 2];
        }
    }
    const mean = rgb.map(channel => channel / (2 * radius + 1) ** 2);
    return {column, row, mean, luminance: mean[0] * .2126 + mean[1] * .7152 + mean[2] * .0722};
}

function assertSelectiveShadow(baseline, selected, shadow, lit, unaffected) {
    const darkening = baseline[shadow].luminance - selected[shadow].luminance;
    assert.ok(darkening > 15, `${shadow} darkens when its light receives the local shadow map (${darkening.toFixed(1)})`);
    const contrast = selected[lit].luminance - selected[shadow].luminance;
    assert.ok(contrast > 20, `${lit} remains directly lit beside the blocker (${contrast.toFixed(1)})`);
    const unchanged = difference(baseline[unaffected], selected[unaffected]);
    assert.ok(unchanged < 9, `${unaffected} receives no unintended local shadow (${unchanged.toFixed(1)})`);
}

function assertHud(baseline, measured, label) {
    assert.ok(difference(baseline.hud, measured.hud) <= 3, `The authored HUD color stays constant for ${label}`);
}

function difference(a, b) {
    return Math.max(...a.mean.map((channel, index) => Math.abs(channel - b.mean[index])));
}

function hash(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

async function catalog(root) {
    return JSON.parse(await readFile(join(root, 'asset-catalog.json'), 'utf8')).assets;
}
