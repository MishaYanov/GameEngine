import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {traverseInstalledTerrain, writeTerrainTraversalFixture} from './terrain-traversal-fixture.mjs';

const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);
const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && evidenceRoot && screenshotLayer;
const snapshotCall = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewportCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const stateCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const tools = 'editor-terrain-tools';
const scenePath = 'scenes/terrain.json';
const catalogFile = 'asset-catalog.json';
const layers = [
    {id: 'a3cc4f99-bb5c-463c-9b0d-3e60544faf01', path: 'textures/grass.png',
        png: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPwmG3yHwAEXQIXc45RLQAAAABJRU5ErkJggg=='},
    {id: 'a3cc4f99-bb5c-463c-9b0d-3e60544faf02', path: 'textures/clay.png',
        png: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGO46yfxHwAFkgJD8DEOJAAAAABJRU5ErkJggg=='},
];

test('Native terrain tools create, sculpt and paint a shared seam and export its selected revisions', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(evidenceRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(evidenceRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(evidenceRoot), 'terrain-authoring-'));
    const source = join(evidence, 'source');
    const manifest = await writeFixture(source);
    const root = join(source, 'assets');
    let flat, sculpted, painted;
    await withEditor('terrain-authoring-edit', async ({view, pid}) => {
        await openProject(view, manifest);
        await view.click(tools + ' button', {label: 'Terrain'});
        await view.waitFor(optionControl('Layer 2', layers[1].id), 'the catalogued terrain textures');
        await changeChoice(view, 'Layer 1', layers[0].id);
        await changeChoice(view, 'Layer 2', layers[1].id);
        await changeNumber(view, 'Origin X', '-4');
        await changeNumber(view, 'Origin Z', '-2');
        await changeNumber(view, 'Spacing', '0.25');
        await view.click(tools + ' button', {label: 'Create Terrain Tile'});
        await waitForTileCount(view, 1);
        await changeChoice(view, 'Layout', 'neighbor');
        await changeChoice(view, 'Edge', 'east');
        await view.click(tools + ' button', {label: 'Create Terrain Tile'});
        flat = await waitForTileCount(view, 2);
        assert.deepEqual(flat.map(tile => tile.position), [[-4, 0, -2], [0, 0, -2]]);
        const flatSamples = await inspectTiles(root, flat);
        assert.ok(flatSamples.every(tile => tile.heights.every(height => height === 0)));
        assertSeam(flatSamples);
        await frameTerrain(view, flat);

        await changeNumber(view, 'Radius', '1.5');
        await showStroke(view, pid);
        await view.click(tools + ' button', {label: 'Cancel Stroke'});
        await view.waitFor(stateCall + '.then(state => !state.terrain_brush)', 'the canceled draft');
        assert.deepEqual(snapshotTiles(await view.invoke('editor_snapshot')), flat);
        assert.equal((await readCatalog(root)).filter(item => item.kind === 'terrain_tile').length, 2);

        const preview = await showStroke(view, pid);
        const initial = await view.invoke('editor_viewport_editor_state');
        await assert.rejects(view.invoke('editor_commit_terrain_stroke', {request: {
            draft_id: preview.draft_id, scene_id: preview.scene_id,
            expected_generation: initial.workspace_generation, expected_revision: preview.revision - 1,
        }}));
        assert.deepEqual(snapshotTiles(await view.invoke('editor_snapshot')), flat);
        await view.click(tools + ' button', {label: 'Commit Stroke'});
        sculpted = await waitForNewRevisions(view, flat);
        const raised = await inspectTiles(root, sculpted);
        assertSeam(raised);
        assert.ok(raised[0].heights.some(height => height > 0));
        assert.ok(raised[1].heights.some(height => height > 0));
        assert.ok(raised[0].heights.some((height, index) => index % raised[0].columns === raised[0].columns - 1 && height > 0));

        await changeChoice(view, 'Operation', 'paint');
        await changeChoice(view, 'Paint layer', layers[1].id);
        await changeNumber(view, 'Strength', '1');
        await showStroke(view, pid);
        await view.click(tools + ' button', {label: 'Commit Stroke'});
        painted = await waitForNewRevisions(view, sculpted);
        const colorSamples = await inspectTiles(root, painted);
        assertSeam(colorSamples);
        for (const [index, tile] of colorSamples.entries()) {
            assert.deepEqual(tile.heights, raised[index].heights, 'Paint preserves the sculpted surface');
            assert.ok(tile.weights.some(weight => weight[1] > 128), 'Clay dominates samples next to the seam');
            assert.ok(tile.weights.some(weight => weight[0] === 255), 'Samples outside the brush preserve grass');
        }

        await view.click('workspace-toolbar button', {label: 'Undo'});
        await waitForRevisions(view, sculpted, 'Undo preserves the sculpted revisions');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await waitForRevisions(view, painted, 'Redo restores both painted revisions');
        const {revision} = await view.invoke('editor_snapshot');
        const saved = await view.invoke('editor_save_all', {expectedRevision: revision});
        assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty));
        await assertSavedScene(root, painted);
        const catalog = await readCatalog(root);
        assert.ok([...flat, ...sculpted, ...painted].every(tile => catalog.some(asset => asset.id === tile.id)));
        assert.deepEqual(await inspectTiles(root, flat), flatSamples);
    }, {openSample: false});

    const editorFrames = join(evidence, 'editor-frames');
    await mkdir(editorFrames);
    let installed;
    let editor;
    let changedCollisionPixels;
    await withEditor('terrain-authoring-reopen', async ({view}) => {
        await openProject(view, manifest);
        await waitForRevisions(view, painted, 'reopened painted revisions');
        await frameTerrain(view, painted);
        const surface = await view.waitFor(viewportCall + '.then(state => state.visible && !state.error && state.draw_calls >= 2 && state)',
            'the native terrain viewport');
        await delay(250);
        const lit = await captureFrame(editorFrames, join(evidence, 'reopened-terrain.ppm'), surface);
        editor = validateColors(lit.data, 'Editor Scene');
        const options = 'editor-viewport-toolbar button.options-toggle';
        await view.click(options);
        await view.click('#scene-viewport-options button', {label: 'Colliders'});
        await view.waitFor(stateCall + '.then(state => state.settings.colliders)', 'native Collider display enabled');
        await view.click(options);
        await delay(250);
        const collision = await captureFrame(editorFrames, join(evidence, 'collision-overlay.ppm'), surface, lit.index);
        changedCollisionPixels = changedPixels(lit.data, collision.data);
        assert.ok(changedCollisionPixels > 100, 'The native collision overlay draws the actual terrain');

        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(snapshotCall + '.then(state => state.mode === "play")', 'Editor Play with authored terrain');
        await view.waitFor(stateCall + '.then(state => state.settings.view === "game")', 'Game viewport');
        const gameSurface = await view.waitFor(viewportCall + '.then(state => state.visible && !state.error && state.draw_calls >= 2 && state)',
            'the terrain rendered in Editor Play');
        await delay(250);
        const playing = await captureFrame(editorFrames, join(evidence, 'editor-play.ppm'), gameSurface, collision.index);
        editor.play = validateColors(playing.data, 'Editor Play');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(snapshotCall + '.then(state => state.mode === "edit" && state)', 'Stop Play');

        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const exportedRoot = join(installed.path, 'assets');
        await assertSavedScene(exportedRoot, painted);
        const exported = await readCatalog(exportedRoot);
        assert.deepEqual(exported.filter(asset => asset.kind === 'terrain_tile').map(asset => asset.id).sort(),
            painted.map(tile => tile.id).sort());
        assert.deepEqual(await inspectTiles(exportedRoot, painted), await inspectTiles(root, painted));
    }, {openSample: false, environment: captureEnvironment(editorFrames, '0-63')});

    const sourcePath = await realpath(source);
    assert.equal(relative(evidence, sourcePath), 'source');
    await rename(sourcePath, join(evidence, 'source-unavailable'));
    const player = await runPlayer(evidence, installed.path);
    await writeFile(join(evidence, 'terrain-authoring-report.json'), JSON.stringify({
        flat, sculpted, painted, editor, changedCollisionPixels, player, exportPath: installed.path,
    }, null, 2) + '\n');
    console.log('Terrain authoring qualification evidence: ' + evidence);
});

test('Installed Player walks over a terrain seam and bridge before a steep slope blocks the route', {
    skip: configured ? false : 'Set the packaged Editor and output path on a Windows test desktop',
    timeout: 140_000,
}, async () => {
    assert.ok(isAbsolute(evidenceRoot));
    await mkdir(evidenceRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(evidenceRoot), 'terrain-traversal-'));
    const manifest = await writeTerrainTraversalFixture(join(evidence, 'source'));
    let installation;
    await withEditor('terrain-route-export', async ({view}) => {
        await openProject(view, manifest);
        await waitForTileCount(view, 2);
        const {revision} = await view.invoke('editor_snapshot');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false});
    const image = join(installation.path, 'game.exe');
    assert.ok((await readFile(image)).equals(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const route = await traverseInstalledTerrain(installation.path, evidence);
    await writeFile(join(evidence, 'terrain-route-report.json'), JSON.stringify(route, null, 2) + '\n');
    console.log('Terrain traversal qualification evidence: ' + evidence);
});

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'textures'].map(path => mkdir(join(assets, path), {recursive: true})));
    const records = await Promise.all(layers.map(async ({id, path, png}) => {
        const bytes = Buffer.from(png, 'base64');
        await writeFile(join(assets, path), bytes);
        return {id, path, kind: 'texture', revision: 1, bytes: bytes.length, fingerprint: sha256(bytes)};
    }));
    const manifest = join(root, 'project.json');
    await Promise.all([
        writeFile(join(assets, catalogFile), JSON.stringify({schema_version: 1, assets: records})),
        writeFile(join(assets, scenePath), JSON.stringify({
            schema_version: 7, bindings: {}, entities: [], lights: [],
            camera: {position: [0, 8, 6], pitch: -Math.atan2(8, 6), yaw: 0, vertical_fov: .8, near: .1, far: 100},
            environment: {ambient_linear: [1, 1, 1], sky_exposure_ev: 0},
        })),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: 'Terrain Qualification', fixed_hz: 60,
            max_catchup_steps: 8, behaviors: [], startup_scene_id: 'terrain', scenes: [{id: 'terrain', asset_path: scenePath}]})),
    ]);
    return manifest;
}

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Terrain Qualification")',
        'the terrain workspace');
    await view.resize(1420, 840);
}

function terrainControl(name, kind) {
    return `Array.from(document.querySelectorAll(${JSON.stringify(tools + ' label')}))` +
        `.find(label => label.firstChild.textContent.trim() === ${JSON.stringify(name)})?.querySelector(${JSON.stringify(kind)})`;
}

function optionControl(name, value) {
    return `Array.from((${terrainControl(name, 'select')})?.options ?? []).some(option => option.value === ${JSON.stringify(value)} && !option.disabled)`;
}

async function changeChoice(view, name, value) {
    await view.waitFor(optionControl(name, value), `${name} contains ${value}`);
    assert.equal(await view.evaluate(`(() => { const control = ${terrainControl(name, 'select')}; ` +
        `control.value = ${JSON.stringify(value)}; control.dispatchEvent(new Event("input", {bubbles:true})); ` +
        'control.dispatchEvent(new Event("change", {bubbles:true})); return control.value; })()'), value);
}

async function changeNumber(view, name, value) {
    await view.evaluate(`(${terrainControl(name, 'input')}).dataset.terrainTestInput = ${JSON.stringify(name)}`);
    await view.fill(`${tools} input[data-terrain-test-input=${JSON.stringify(name)}]`, value);
}

function snapshotTiles(snapshot) {
    return snapshot.document.entities.filter(entity => entity.terrain_tile)
        .map(entity => ({key: entity.key, position: entity.transform.position, id: entity.terrain_tile.settings.asset_id}))
        .sort((a, b) => a.position[0] - b.position[0]);
}

async function waitForTileCount(view, count) {
    return snapshotTiles(await view.waitFor(snapshotCall + `.then(state => ` +
        `state.document.entities.filter(entity => entity.terrain_tile).length === ${count} && state)`, `${count} authored terrain tiles`));
}

async function waitForNewRevisions(view, before) {
    const prior = JSON.stringify(before.map(tile => tile.id));
    return snapshotTiles(await view.waitFor(snapshotCall + '.then(state => {' +
        ' const ids = state.document.entities.flatMap(entity => entity.terrain_tile ? [entity.terrain_tile.settings.asset_id] : []);' +
        `return ids.length === ${before.length} && ids.every(id => !${prior}.includes(id)) && state; })`, 'all affected revisions updated'));
}

function waitForRevisions(view, tiles, label) {
    const expected = JSON.stringify(Object.fromEntries(tiles.map(tile => [tile.key, tile.id])));
    return view.waitFor(snapshotCall + '.then(state => Object.entries(' + expected + ').every(([key,id]) => ' +
        'state.document.entities.find(entity => entity.key === key)?.terrain_tile?.settings.asset_id === id))', label);
}

async function frameTerrain(view, tiles) {
    const {revision} = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {
        request: {expected_revision: revision, command: {type: 'select', keys: tiles.map(tile => tile.key)}},
    });
    await view.waitFor(viewportCall + '.then(state => state.visible && state.draw_calls >= 2 && state.scene_load?.stage === "presented")',
        'both terrain tile draws');
    await viewportAction(view, {type: 'orient', orientation: 'top'});
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'set_tool', tool: 'hand'});
    await viewportAction(view, {type: 'set_grid', visible: false});
    await viewportAction(view, {type: 'set_colliders', visible: false});
    await viewportAction(view, {type: 'set_show_vertices', visible: false});
}

function viewportAction(view, action) {
    return view.invoke('editor_viewport_action', {action});
}

async function showStroke(view, pid) {
    await view.click(tools + ' button', {label: 'Begin Stroke'});
    await view.waitFor(stateCall + '.then(state => state.terrain_brush?.phase === "aiming")', 'the native terrain brush is aiming');
    const viewport = await pointer(pid, 'info');
    await pointer(pid, 'click', Math.round(viewport.width / 2), Math.round(viewport.height / 2));
    const preview = await view.waitFor(stateCall + '.then(state => state.terrain_brush?.phase === "ready" && state.terrain_brush)',
        'the native terrain stroke preview');
    assert.equal(preview.affected_tiles, 2, 'The brush reaches both sides of the seam');
    assert.ok(preview.affected_samples > 2);
    await view.waitFor(`document.querySelector(${JSON.stringify(tools + ' [role="status"]')})?.textContent.includes("across 2 tiles")`,
        'the displayed preview fulfills the seam edit');
    return preview;
}

async function pointer(pid, action, ...positions) {
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action, ...positions.map(String),
    ], {timeout: 5000, windowsHide: true});
    const target = JSON.parse(stdout);
    assert.equal(target.pid, pid);
    assert.equal(target.foreground_unchanged, true);
    return target;
}

async function readCatalog(root) {
    return JSON.parse(await readFile(join(root, catalogFile), 'utf8')).assets;
}

async function assertSavedScene(root, tiles) {
    const scene = JSON.parse(await readFile(join(root, scenePath), 'utf8'));
    for (const tile of tiles) {
        const entity = scene.entities.find(item => item.key === tile.key);
        assert.deepEqual(entity.transform.position, tile.position);
        const terrain = entity.components.find(component => component.data.kind === 'terrain_tile');
        assert.equal(terrain.data.settings.asset_id, tile.id);
        assert.equal(terrain.enabled, true);
    }
}

async function inspectTiles(root, tiles) {
    const catalog = await readCatalog(root);
    return Promise.all(tiles.map(async tile => {
        const asset = catalog.find(entry => entry.id === tile.id);
        assert.equal(asset.kind, 'terrain_tile');
        assert.deepEqual(asset.dependencies, layers.map(layer => layer.id));
        assert.match(asset.path, /^terrain-[0-9a-f-]+\.terrain-tile$/);
        const binary = await readFile(join(root, asset.path));
        assert.equal(binary.length, asset.bytes);
        assert.equal(sha256(binary), asset.fingerprint);
        assert.equal(binary.toString('ascii', 0, 4), 'GETT');
        assert.equal(binary.readUInt16LE(4), 1);
        const terrainId = binary.toString('ascii', 6, 42);
        const grid = [binary.readInt32LE(42), binary.readInt32LE(46)];
        const columns = binary.readUInt32LE(50), rows = binary.readUInt32LE(54);
        assert.equal(columns, 17);
        assert.equal(rows, 17);
        const count = columns * rows;
        const layerCount = binary.readUInt8(66);
        assert.equal(layerCount, layers.length);
        assert.deepEqual(layers.map((_, index) => binary.toString('ascii', 67 + index * 36, 103 + index * 36)), layers.map(layer => layer.id));
        const heightOffset = 67 + layerCount * 36;
        const weightOffset = heightOffset + count * 4 + (columns - 1) * (rows - 1);
        assert.equal(binary.length, weightOffset + count * 4);
        const heights = Array.from({length: count}, (_, index) => binary.readFloatLE(heightOffset + index * 4));
        const diagonals = [...binary.subarray(heightOffset + count * 4, weightOffset)];
        assert.ok(diagonals.every(diagonal => diagonal === 0 || diagonal === 1));
        const weights = Array.from({length: count}, (_, index) => [...binary.subarray(weightOffset + index * 4, weightOffset + (index + 1) * 4)]);
        for (const weight of weights) assert.equal(weight.reduce((sum, value) => sum + value), 255);
        return {terrainId, grid, columns, rows, heights, diagonals, weights};
    }));
}

function assertSeam([west, east]) {
    assert.equal(west.terrainId, east.terrainId);
    assert.deepEqual(west.grid, [0, 0]);
    assert.deepEqual(east.grid, [1, 0]);
    for (let row = 0; row < west.rows; row++) {
        const a = row * west.columns + west.columns - 1;
        const b = row * east.columns;
        assert.equal(west.heights[a], east.heights[b]);
        assert.deepEqual(west.weights[a], east.weights[b]);
    }
}

function sha256(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

function captureEnvironment(frames, numbers) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: numbers};
}

async function captureFrame(directory, path, surface, previous = -1) {
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
        const frames = (await readdir(directory)).filter(file => /^\d+\.ppm$/.test(file)).map(Number.parseFloat);
        const recent = frames.filter(index => index > previous).sort((first, second) => second - first);
        for (const index of recent) {
            const bytes = await readFile(join(directory, index + '.ppm'));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]), height = Number(header[2]);
            if (surface && (surface.width !== width || surface.height !== height)) continue;
            if (bytes.length !== header[0].length + width * height * 3) continue;
            await writeFile(path, bytes);
            return {index, data: bytes.subarray(header[0].length)};
        }
        await delay(75);
    }
    throw new Error('No complete native Vulkan frame for ' + path);
}

function validateColors(pixels, label) {
    let grass = 0, clay = 0;
    for (let index = 0; index < pixels.length; index += 3) {
        const [r, g, b] = [pixels[index], pixels[index + 1], pixels[index + 2]];
        if (g - r > 20 && g - b > 20) grass++;
        if (r - g > 35 && r - b > 35) clay++;
    }
    assert.ok(grass > 1000 && clay > 200, `${label} shows both terrain layers: ${grass} grass pixels and ${clay} clay pixels`);
    return {grass, clay};
}

function changedPixels(first, second) {
    assert.equal(first.length, second.length);
    let changed = 0;
    for (let index = 0; index < first.length; index += 3) {
        if (first[index] !== second[index] || first[index + 1] !== second[index + 1] || first[index + 2] !== second[index + 2]) changed++;
    }
    return changed;
}

async function runPlayer(evidence, installation) {
    const executable = join(installation, 'game.exe');
    const supplied = join(packageDirectory, 'release', 'player', 'game.exe');
    assert.ok((await readFile(executable)).equals(await readFile(supplied)));
    const frames = join(evidence, 'player-frames');
    const cwd = join(evidence, 'player-cwd');
    const appPaths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(appPaths).map(path => mkdir(path, {recursive: true}))]);
    const startup = await execute(executable, ['--smoke-test'], {cwd, timeout: 45_000, windowsHide: true,
        env: {...process.env, ...appPaths, ...captureEnvironment(frames, '0-7')}});
    assert.match(startup.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    const frame = await captureFrame(frames, join(evidence, 'standalone-terrain.ppm'));
    return validateColors(frame.data, 'Standalone Player');
}
