import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const exec = promisify(execFile);
const scenePath = 'scenes/water.json';
const catalogPath = 'asset-catalog.json';
const patternId = 'a3cc4f99-bb5c-463c-9b0d-3e60544fc001';
const patternPath = 'textures/water-pattern.png';
const pattern = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAI0lEQVR4nGPQ1dX9j4wZ7ty58x8ZM1RUVPxHxgxbtmz5j4wBHrcqbX88YhQAAAAASUVORK5CYII=', 'base64');
const camera = {position: [0, 8, 6], yaw: 0, pitch: -Math.atan2(8, 6), vertical_fov: .8, near: .1, far: 100};
const nativeCaptureInterval = 450;
const snapshotCall = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewportCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const viewportState = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const panel = 'editor-water-tools';
const riverPoints = [[3.7, .12, 0, 1.6, 2.25], [1.9, .12, 0, 1.8, 2.25], [0, .12, 0, 1.8, 2.25]];
const pondPoints = [[-3.8, -1.6], [0, -1.6], [0, 1.6], [-3.8, 1.6]];
const probes = {river: [2.7, .2, .15], pond: [-2.3, .12, 0], bridge: [1.15, .525, 0], bank: [2.7, -.125, 1.65]};

test('Native water tools preserve authored recipes and show flow only on the moving river in Editor and Player', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 220_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'water-authoring-'));
    const source = join(evidence, 'source');
    const manifest = await writeFixture(source);
    const assets = join(source, 'assets');
    let initialRiver, pond, updatedRiver;
    await withEditor('water-authoring-edit', async ({view}) => {
        await openProject(view, manifest);
        await view.click(panel + ' button', {label: 'Water and Watershed'});
        await setChoice(view, 'Workflow', 'water');
        await setChoice(view, 'Shape', 'river');
        await setCommonFields(view, 'River Check', .68);
        await setChoice(view, 'Surface pattern', patternId);
        await setRiverPoints(view, riverPoints);
        await commitWater(view, 'River Check');
        initialRiver = waterRecord(await view.invoke('editor_snapshot'), 'River Check');
        const original = await readRecipe(assets, initialRiver.id);
        assert.equal(original.recipe.surface_pattern, patternId);
        assert.deepEqual(original.catalog.dependencies, [patternId]);
        assertRecipeRiver(original.recipe, riverPoints);

        await setChoice(view, 'Water surface', '');
        await setChoice(view, 'Shape', 'body');
        await setCommonFields(view, 'Pond Check', .68);
        await setChoice(view, 'Surface pattern', '');
        await setNumber(view, 'Elevation', .12);
        await ensurePoints(view, pondPoints.length);
        for (const [index, [x, z]] of pondPoints.entries()) {
            await setNumber(view, `Point ${index + 1} X`, x);
            await setNumber(view, `Point ${index + 1} Z`, z);
        }
        await commitWater(view, 'Pond Check');
        pond = waterRecord(await view.invoke('editor_snapshot'), 'Pond Check');
        const standing = await readRecipe(assets, pond.id);
        assert.equal(standing.recipe.shape.kind, 'body');
        assert.equal(standing.recipe.shape.elevation, .12);
        assert.deepEqual(standing.recipe.shape.boundary, pondPoints);
        assert.deepEqual(standing.catalog.dependencies ?? [], []);

        await setChoice(view, 'Water surface', initialRiver.key);
        await setNumber(view, 'Point 1 Width', 2.2);
        await setNumber(view, 'Point 1 Y', .3);
        await commitWater(view, 'River Check', initialRiver.id);
        updatedRiver = waterRecord(await view.invoke('editor_snapshot'), 'River Check');
        const revised = await readRecipe(assets, updatedRiver.id);
        const edited = riverPoints.map((point, index) => index === 0 ? [point[0], .3, point[2], 2.2, point[4]] : point);
        assertRecipeRiver(revised.recipe, edited);
        assert.equal(revised.recipe.surface_pattern, patternId);
        assert.deepEqual((await readRecipe(assets, initialRiver.id)).bytes, original.bytes);
        const {revision} = await view.invoke('editor_snapshot');
        const saved = await view.invoke('editor_save_all', {expectedRevision: revision});
        assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty));
        await verifySavedRecords(assets, [updatedRiver, pond]);
    }, {openSample: false});

    const editorFrames = join(evidence, 'editor-frames');
    await mkdir(editorFrames);
    let installed;
    let editor;
    await withEditor('water-authoring-reopen', async ({view}) => {
        await openProject(view, manifest);
        const reopened = await view.invoke('editor_snapshot');
        assert.deepEqual(waterRecord(reopened, 'River Check'), updatedRiver);
        assert.deepEqual(waterRecord(reopened, 'Pond Check'), pond);
        await view.waitFor(viewportCall + '.then(s => s.visible && !s.error && s.draw_calls >= 3 && s.water_draw_calls === 2)', 'native Scene water and opaque draws');
        await view.click(panel + ' button', {label: 'Water and Watershed'});
        await setChoice(view, 'Water surface', updatedRiver.key);
        await setNumber(view, 'Point 1 Width', 4.5);
        await setNumber(view, 'Point 2 Width', 4.5);
        await view.click(panel + ' button', {label: 'Preview Water Surface'});
        await view.waitFor(`document.querySelector(${JSON.stringify(panel + ' [role="status"]')})?.textContent.includes("Preview shows")`,
            'the Scene-only outline for a wider river draft');
        await delay(150);
        const preview = await latestFrame(editorFrames, -1);
        await writeFile(join(evidence, 'editor-scene-water-preview.ppm'), preview.bytes);
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(viewportState + '.then(s => s.settings.view === "game")', 'native Game viewport');
        await view.waitFor(`!document.querySelector(${JSON.stringify(panel + ' [role="status"]')})?.textContent.includes("Preview shows")`,
            'the pending water outline is absent from Game mode');
        const playSurface = () => view.waitFor(viewportCall +
            '.then(s => s.visible && !s.error && s.draw_calls >= 3 && s.water_draw_calls === 2 && s)',
            'the native water pass in Editor Play');
        await playSurface();
        const previous = Math.max(preview.index, ...await frameNumbers(editorFrames));
        const captured = await sequence(editorFrames, evidence, 'editor-play', previous, playSurface);
        const surface = await playSurface();
        editor = {...captured,
            waterDrawCalls: surface.water_draw_calls, gpuTimeMs: surface.gpu_time_ms};
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(snapshotCall + '.then(s => s.mode === "edit" && s)', 'Stop Play');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const packaged = join(installed.path, 'assets');
        await verifySavedRecords(packaged, [updatedRiver, pond]);
        assert.deepEqual(await readFile(join(packaged, patternPath)), pattern);
        const entries = await readCatalog(packaged);
        assert.deepEqual(entries.filter(entry => entry.kind === 'water_recipe').map(entry => entry.id).sort(), [updatedRiver.id, pond.id].sort());
        for (const record of [updatedRiver, pond]) {
            assert.deepEqual((await readRecipe(packaged, record.id)).bytes, (await readRecipe(assets, record.id)).bytes);
        }
    }, {openSample: false, environment: captureEnv(editorFrames)});

    const sourcePath = await realpath(source);
    assert.equal(relative(evidence, sourcePath), 'source');
    await rename(sourcePath, join(evidence, 'source-unavailable'));
    const player = await captureInstalledPlayer(installed.path, evidence);
    for (const probe of ['pond', 'bridge', 'bank']) {
        const gap = editor.samples[probe].mean.map((value, index) => Math.abs(value - player.samples[probe].mean[index]));
        assert.ok(gap.every(value => value < 14), `The ${probe} renders consistently without Scene-only overlay pixels`);
    }
    await writeFile(join(evidence, 'water-authoring-report.json'), JSON.stringify({
        initialRiver, updatedRiver, pond, camera, sampleIntervalMs: nativeCaptureInterval, editor, player, exportPath: installed.path,
    }, null, 2) + '\n');
    console.log('Water authoring qualification evidence: ' + evidence);
});

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'textures', 'models'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const scene = {schema_version: 1, bindings: {}, camera, lights: [],
        environment: {ambient_linear: [1, 1, 1], sky_exposure_ev: 0}, entities: [
            solid('ground', [0, -.625, 0], [9, 1, 5]),
            solid('bridge', [1.15, .375, 0], [.6, .3, 3.2]),
        ]};
    const manifest = join(root, 'project.json');
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models', 'cube.glb')),
        writeFile(join(assets, patternPath), pattern),
        writeFile(join(assets, catalogPath), JSON.stringify({schema_version: 1, assets: [{
            id: patternId, path: patternPath, kind: 'texture', revision: 1, bytes: pattern.length, fingerprint: digest(pattern),
        }]})),
        writeFile(join(assets, scenePath), JSON.stringify(scene)),
        writeFile(manifest, JSON.stringify({schema_version: 1, name: 'Water Qualification', fixed_hz: 60,
            max_catchup_steps: 8, behaviors: [], startup_scene_id: 'water', scenes: [{id: 'water', asset_path: scenePath}]})),
    ]);
    return manifest;
}

function solid(key, position, scale) {
    return {key, name: key, active: true, transform: {position, scale, rotation: [0, 0, 0]}, components: [{
        id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer', model_path: 'models/cube.glb', mesh_index: 0},
    }]};
}

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Water Qualification")', 'the water workspace');
    await view.resize(1420, 840);
}

function control(name, tag) {
    const label = JSON.stringify(name);
    return `Array.from(document.querySelectorAll(${JSON.stringify(panel + ' ' + tag)})).find(control => ` +
        `control.getAttribute("aria-label") === ${label} || control.closest("label")?.firstChild?.textContent?.trim() === ${label})`;
}

async function setChoice(view, name, value) {
    const select = control(name, 'select');
    const literal = JSON.stringify(value);
    await view.waitFor(`(() => {const select = ${select}; return !!select && !select.matches(':disabled') && ` +
        `Array.from(select.options).some(option => option.value === ${literal} && !option.disabled);})()`, `${name} contains ${value}`);
    await view.evaluate(`(() => {const select = ${select}; select.value = ${literal}; ` +
        'select.dispatchEvent(new Event("input", {bubbles:true})); select.dispatchEvent(new Event("change", {bubbles:true}));})()');
    await view.waitFor(`(${select})?.value === ${literal}`, `${name} selection ${value}`);
    if (name === 'Water surface') {
        await view.waitFor(`!!(${control('Name', 'input')}) === ${value === ''}`,
            value ? 'the existing water recipe form' : 'the new water recipe form');
    }
}

async function setNumber(view, label, value) {
    const field = control(label, 'input');
    await view.waitFor(`(() => {const field = ${field}; return !!field && !field.matches(':disabled');})()`, `${label} input`);
    await view.evaluate(`(${field}).dataset.waterTestInput = ${JSON.stringify(label)}`);
    await view.fill(`${panel} input[data-water-test-input=${JSON.stringify(label)}]`, String(value));
}

async function setCommonFields(view, name, opacity) {
    for (const [label, value] of Object.entries({Name: name, 'Origin X': 0, 'Origin Y': 0, 'Origin Z': 0,
        Red: .045, Green: .34, Blue: .88, Opacity: opacity})) await setNumber(view, label, value);
}

async function ensurePoints(view, count) {
    for (let index = 1; index <= count; index++) {
        const hasPoint = await view.evaluate(`!!(${control(`Point ${index} X`, 'input')})`);
        if (!hasPoint) await view.click(panel + ' button', {label: 'Add Point'});
        await view.waitFor(`!!(${control(`Point ${index} X`, 'input')})`, `point ${index}`);
    }
    assert.equal(await view.evaluate(`!!(${control(`Point ${count + 1} X`, 'input')})`), false, 'Use the intended authored point count');
}

async function setRiverPoints(view, points) {
    await ensurePoints(view, points.length);
    for (const [index, point] of points.entries()) {
        for (const [axis, value] of ['X', 'Y', 'Z', 'Width', 'Speed'].map((axis, axisIndex) => [axis, point[axisIndex]])) {
            await setNumber(view, `Point ${index + 1} ${axis}`, value);
        }
    }
}

async function commitWater(view, name, previousId = null) {
    const before = await view.invoke('editor_snapshot');
    await view.click(panel + ' button', {label: 'Preview Water Surface'});
    await view.waitFor(`Array.from(document.querySelectorAll(${JSON.stringify(panel + ' button')}))` +
        `.some(button => button.textContent.trim() === 'Commit Water Surface' && !button.matches(':disabled'))`, 'the native water preview');
    assert.equal((await view.invoke('editor_snapshot')).revision, before.revision, 'Preview preserves authored state');
    await view.click(panel + ' button', {label: 'Commit Water Surface'});
    await view.waitFor(snapshotCall + '.then(s => {const surface = s.document.entities.find(entity => ' +
        `entity.name === ${JSON.stringify(name)})?.water_surface; return !!surface && surface.settings.asset_id !== ${JSON.stringify(previousId)};})`,
    `the committed ${name} revision`);
}

function waterRecord(snapshot, name) {
    const entity = snapshot.document.entities.find(candidate => candidate.name === name);
    assert.ok(entity?.water_surface?.enabled, name + ' is an authored Water Surface');
    return {key: entity.key, id: entity.water_surface.settings.asset_id};
}

function assertRecipeRiver(recipe, points) {
    assert.equal(recipe.shape.kind, 'river');
    assert.deepEqual(recipe.shape.points.map(point => [...point.position, point.width, point.speed]), points);
}

async function readCatalog(root) {
    return JSON.parse(await readFile(join(root, catalogPath), 'utf8')).assets;
}

async function readRecipe(root, id) {
    const catalog = (await readCatalog(root)).find(entry => entry.id === id);
    assert.equal(catalog.kind, 'water_recipe');
    assert.match(catalog.path, /^[0-9a-z\/-]+\.water\.json$/);
    const bytes = await readFile(join(root, catalog.path));
    assert.equal(bytes.length, catalog.bytes);
    assert.equal(digest(bytes), catalog.fingerprint);
    return {catalog, bytes, recipe: JSON.parse(bytes.toString('utf8'))};
}

async function verifySavedRecords(root, records) {
    const scene = JSON.parse(await readFile(join(root, scenePath), 'utf8'));
    for (const {key, id} of records) {
        const entity = scene.entities.find(candidate => candidate.key === key);
        const surface = entity.components.find(component => component.data.kind === 'water_surface');
        assert.ok(surface.enabled);
        assert.equal(surface.data.settings.asset_id, id);
    }
}

function digest(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

function captureEnv(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-105'};
}

async function frameNumbers(directory) {
    return (await readdir(directory)).filter(file => /^\d+\.ppm$/.test(file)).map(file => parseInt(file, 10));
}

async function latestFrame(directory, after, deadline = Date.now() + 8000) {
    while (Date.now() < deadline) {
        const candidates = (await frameNumbers(directory)).filter(frame => frame > after).sort((a, b) => b - a);
        for (const index of candidates) {
            const bytes = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const [width, height] = [Number(header[1]), Number(header[2])];
            if (bytes.length !== header[0].length + width * height * 3) continue;
            return {index, width, height, bytes, data: bytes.subarray(header[0].length)};
        }
        await delay(45);
    }
    throw new Error('No new complete native water frame in ' + directory);
}

async function sequence(frames, evidence, label, previous, readSurface) {
    // Play can present at the old Scene size while the native viewport resizes.
    // Restart the interval on a resize, never on a failed pixel comparison.
    const deadline = Date.now() + 8000;
    let first = await latestFrame(frames, previous, deadline);
    let second, measuredInterval;
    while (true) {
        const start = performance.now();
        await delay(nativeCaptureInterval);
        second = await latestFrame(frames, first.index, deadline);
        measuredInterval = performance.now() - start;
        const surface = await readSurface();
        if ([first, second].every(frame => frame.width === surface.width && frame.height === surface.height)) break;
        first = second;
    }
    await Promise.all([writeFile(join(evidence, `${label}-first.ppm`), first.bytes),
        writeFile(join(evidence, `${label}-later.ppm`), second.bytes)]);
    const samples = {};
    for (const [name, point] of Object.entries(probes)) {
        const before = patch(first, point);
        const after = patch(second, point);
        const mean = [0, 1, 2].map(channel => before.reduce((sum, sample) => sum + sample[channel], 0) / before.length);
        const changed = before.filter((sample, index) => sample.some((value, channel) => Math.abs(value - after[index][channel]) > 2)).length;
        samples[name] = {mean, changed, total: before.length};
    }
    for (const name of ['river', 'pond']) {
        assert.ok(samples[name].mean[2] - samples[name].mean[0] > 26,
            `${label} ${name} visibly tints the opaque bottom: ${JSON.stringify(samples[name])}`);
    }
    for (const name of ['bridge', 'bank']) {
        assert.ok(samples[name].mean[2] - samples[name].mean[0] < 18,
            `${label} ${name} remains opaque and free of authoring markers: ${JSON.stringify(samples[name])}`);
    }
    assert.ok(samples.river.changed > 28, `${label} river flow changes the image over time: ${JSON.stringify(samples.river)}`);
    for (const name of ['pond', 'bridge', 'bank']) assert.ok(samples[name].changed <= 5, `${label} ${name} is static`);
    return {frameIndices: [first.index, second.index], width: first.width, height: first.height, measuredInterval, samples};
}

function patch({width, height, data}, [x, y, z]) {
    const [cx, cy, cz] = camera.position;
    const cosine = Math.cos(camera.pitch), sine = Math.sin(camera.pitch);
    const depth = (y - cy) * sine - (z - cz) * cosine;
    const focalScale = height / (2 * Math.tan(camera.vertical_fov / 2) * depth);
    const column = Math.round(width / 2 + (x - cx) * focalScale);
    const row = Math.round(height / 2 - ((y - cy) * cosine + (z - cz) * sine) * focalScale);
    assert.ok(column >= 6 && column < width - 6 && row >= 6 && row < height - 6);
    const patch = [];
    for (let dy = -6; dy <= 6; dy++) for (let dx = -6; dx <= 6; dx++) {
        const index = ((row + dy) * width + column + dx) * 3;
        patch.push(data.subarray(index, index + 3));
    }
    return patch;
}

async function captureInstalledPlayer(installation, evidence) {
    const executable = join(installation, 'game.exe');
    assert.ok((await readFile(executable)).equals(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const frames = join(evidence, 'player-frames');
    const cwd = join(evidence, 'player-runtime');
    const appPaths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(appPaths).map(path => mkdir(path, {recursive: true}))]);
    const child = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...appPaths, ...captureEnv(frames)}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('exit', code => resolve({code}));
    });
    const deliver = async action => {
        const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', nativePointer, String(child.pid), executable, action], {timeout: 6000, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
    };
    try {
        const initial = await latestFrame(frames, -1);
        await deliver('player-route-focus');
        const result = await sequence(frames, evidence, 'player', initial.index, () => initial);
        await deliver('player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(8000, {timeout: true})]), {code: 0});
        return result;
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
    }
}
