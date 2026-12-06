import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {copyFile, mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';
import {writeNormalMapFixture} from './native-normal-map-fixture.mjs';
import {checkpointOrder, destination, entry, writePlaytestFixture} from './playtest-qualification-fixture.mjs';

const output = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const layer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const exec = promisify(execFile);
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const rendered = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const tools = 'editor-playtest-tools';
const propPath = 'prefabs/modular-threshold.json';
const projectName = 'Architectural Gate Qualification';
const camera = {position: [64, 1.5, 10], pitch: 0, yaw: 0, vertical_fov: .95, near: .1, far: 26};
const panels = [{offset: -2.4, depth: 7}, {offset: 2.8, depth: 14}];
const height = 10;
const modes = ['perspective', 'orthographic'];

test('Architectural Gate B measures a reusable threshold, compares its study cameras, and replays its independent export', {
    skip: process.platform === 'win32' && packageDirectory && output && layer ? false : 'Set the stock Windows package, output root and Vulkan screenshot layer',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(output) && isAbsolute(layer));
    await readFile(join(layer, 'VkLayer_screenshot.json'));
    await mkdir(output, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(output), 'gate-b-architecture-'));
    const source = join(evidence, 'source');
    const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const manifest = await writeArchitecture(source, evidence);
    const cameras = {};
    const projection = {};
    let routeCamera, prop, ruler, record, editorReplay, installed;

    await withEditor('gate-b-architecture-author', async ({view, pid}) => {
        await openWorkspace(view, manifest);
        const opened = await view.invoke('editor_snapshot');
        routeCamera = opened.document.default_game_camera;
        if (!routeCamera) {
            const created = await edit(view, {type: 'create_camera'});
            [routeCamera] = created.selection;
            assert.equal(created.document.default_game_camera, routeCamera);
            await edit(view, {type: 'rename', key: routeCamera, name: 'Passage route camera'});
            await edit(view, {type: 'set_camera', camera: opened.document.camera});
        }
        assert.ok(routeCamera, 'Passage has a named native camera at the normal route pose');
        prop = await authorThreshold(view);
        ruler = await measureThreshold(view, pid, image, prop.placements[0]);
        for (const mode of modes) {
            const created = await edit(view, {type: 'create_camera'});
            const [key] = created.selection;
            await edit(view, {type: 'rename', key, name: `Gate study ${mode}`});
            await edit(view, {type: 'set_default_game_camera', key});
            await edit(view, {type: 'set_camera', camera: {...camera, ...(mode === 'orthographic'
                ? {projection: {mode, vertical_height: height}} : {})}});
            cameras[mode] = key;
        }
        await save(view);
    }, {openSample: false});

    for (const mode of modes) {
        const frames = join(evidence, `${mode}-frames`);
        await mkdir(frames);
        await withEditor(`gate-b-architecture-${mode}`, async ({view}) => {
            await openWorkspace(view, manifest);
            const reopened = await view.invoke('editor_snapshot');
            assertThresholds(reopened.document.entities, prop);
            for (const lensMode of modes) {
                const entity = reopened.document.entities.find(value => value.key === cameras[lensMode]);
                assert.equal(entity?.name, `Gate study ${lensMode}`);
                assert.deepEqual(entity.transform.position, camera.position);
                assert.equal(entity.camera.settings.lens.projection?.mode ?? 'perspective', lensMode);
            }
            await edit(view, {type: 'set_default_game_camera', key: cameras[mode]});
            await save(view);
            await view.evaluate('location.replace("/editor?camera=" + performance.now()); true');
            await view.waitFor('document.querySelector("editor-workspace")', 'reopened camera workspace');
            await view.waitFor(rendered + '.then(s => s.visible && !s.error && s.draw_calls > 0)', 'native Scene frame');
            const prior = Math.max(-1, ...await frameIndices(frames));
            await view.click('workspace-toolbar button', {label: 'Play'});
            await view.waitFor(viewport + '.then(s => s.settings.view === "game" && s.game_status)', 'study camera in Game');
            await delay(500);
            const surface = await view.waitFor(rendered + '.then(s => s.visible && !s.error && s.draw_calls > 0 && s.instances === 2 && s)', 'the two rendered study objects');
            projection[mode] = await measureProjection(frames, prior, surface, mode, evidence);
            await view.click('workspace-toolbar button', {label: 'Stop'});
            await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'stop camera study');
        }, {openSample: false, environment: {VK_LAYER_PATH: layer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
            VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-63'}});
    }

    const tracePath = join(evidence, 'architecture-route.json');
    await withEditor('gate-b-architecture-route', async ({view, pid}) => {
        await openWorkspace(view, manifest);
        await edit(view, {type: 'set_default_game_camera', key: routeCamera});
        await save(view);
        await view.evaluate('location.replace("/editor?route=" + performance.now()); true');
        await view.waitFor('document.querySelector("editor-workspace")', 'restored route camera workspace');
        record = await recordRoute(view, pid, image, evidence, tracePath);
        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} > details > summary`);
        await view.click(`${tools} button`, {label: 'Replay Playtest'});
        await choosePlaytestFile(pid, evidence, 'Replay Playtest', tracePath);
        const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
        await view.waitFor(playtestStatus(generation) + '.then(s => s.replaying)', 'the recorded route replaying');
        const terminal = await view.waitFor(playtestStatus(generation) + '.then(s => !s.replaying && (s.result || s.error) && s)', 'the recorded route completed in Editor');
        assert.equal(terminal.error, undefined, terminal.error);
        editorReplay = terminal.result;
        assert.deepEqual(editorReplay, record);
        const after = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && s)', 'saved route after replay');
        const exportRoot = join(evidence, 'exports');
        await mkdir(exportRoot);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: after.revision, destination: exportRoot});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const path = join('assets', 'scenes', `${entry}.json`);
        const authored = await readJson(join(source, path));
        assertThresholds(authored.entities, prop);
        const playable = {...authored, entities: authored.entities.map(({linked_prefab, ...entity}) => entity)};
        const savedScene = await readJson(join(installed.path, path));
        assert.equal(savedScene.default_game_camera, routeCamera);
        assert.deepEqual(savedScene, playable, 'The export keeps the resolved instances and their exact playable scene');
    }, {openSample: false});

    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));
    const {summary: player} = await installedPlaytest(installed.path, tracePath, evidence, {timeout: 90_000});
    assert.deepEqual(player, record, 'The independent Player reproduces checkpoint order and sample positions');
    await writeFile(join(evidence, 'architectural-gate-report.json'), JSON.stringify({
        prop, ruler, projection, record, editorReplay, player, exportPath: installed.path,
    }, null, 2) + '\n');
    console.log('Architectural Gate B evidence: ' + evidence);
});

async function writeArchitecture(source, evidence) {
    const manifest = await writePlaytestFixture(source);
    const project = await readJson(manifest);
    project.name = projectName;
    await writeFile(manifest, JSON.stringify(project));
    const donor = join(evidence, 'study-model');
    await writeNormalMapFixture(donor);
    const assets = join(source, 'assets');
    await mkdir(join(assets, 'prefabs'));
    await copyFile(join(donor, 'assets/models/flat.glb'), join(assets, 'models/study-flat.glb'));
    const path = join(assets, 'scenes', `${entry}.json`);
    const scene = await readJson(path);
    scene.entities.push(...panels.map(({offset, depth}, index) => ({
        key: `study-panel-${index}`, name: `Study panel ${index + 1}`,
        transform: {position: [camera.position[0] + offset, camera.position[1], camera.position[2] - depth],
            rotation: [0, 0, 0], scale: [1, .75, 1]},
        components: [{id: 'mesh', schema_version: 1, enabled: true,
            data: {kind: 'mesh_renderer', model_path: 'models/study-flat.glb', mesh_index: 0}}],
    })));
    await writeFile(path, JSON.stringify(scene));
    return manifest;
}

async function authorThreshold(view) {
    const selected = await edit(view, {type: 'select', keys: ['arch-left', 'arch-right']});
    const original = await view.invoke('editor_create_linked_prefab_source', {path: propPath, expectedRevision: selected.revision});
    assert.equal(original.prefab.entities.length, 2, 'The component source contains both stock cube jambs');
    await view.invoke('editor_prefab_source_close', {draftId: original.draft_id});
    await edit(view, {type: 'delete_selection'});
    const placements = [];
    for (const z of [1.6, -2.4]) {
        const {revision} = await view.invoke('editor_snapshot');
        const draft = await view.invoke('editor_prefab_source_open', {path: propPath, expectedRevision: revision});
        const result = await view.invoke('editor_instantiate_linked_prefab', {
            path: propPath, draftId: draft.draft_id, position: [0, 1.2, z], expectedRevision: revision,
        });
        const placed = result.document.entities.find(entity => entity.linked_prefab?.source.source_id === original.asset_id &&
            Math.abs(entity.transform.position[2] - z) < 1e-6);
        assert.ok(placed, 'The reviewed source is instantiated at the requested route position');
        placements.push(placed.key);
        await view.invoke('editor_prefab_source_close', {draftId: draft.draft_id});
    }
    return {sourceId: original.asset_id, fingerprint: original.fingerprint, placements};
}

function assertThresholds(entities, {sourceId, fingerprint, placements}) {
    const linked = entities.filter(entity => entity.linked_prefab?.source.source_id === sourceId);
    assert.deepEqual(linked.map(entity => entity.key).sort(), [...placements].sort());
    for (const entity of linked) assert.equal(entity.linked_prefab.source.fingerprint, fingerprint);
}

async function measureThreshold(view, pid, image, key) {
    const {document} = await view.invoke('editor_snapshot');
    const jambs = document.entities.filter(entity => entity.parent === key && entity.name.startsWith('arch-'));
    assert.equal(jambs.length, 2);
    await edit(view, {type: 'select', keys: jambs.map(jamb => jamb.key)});
    await view.waitFor(rendered + '.then(s => s.visible && !s.error && s.draw_calls > 0)', 'stock Scene projection');
    for (const action of [{type: 'frame_selection'}, {type: 'orient', orientation: 'front'},
        {type: 'set_projection', projection: 'orthographic'}, {type: 'set_plane', plane: 'xz'}, {type: 'set_snap', enabled: true}]) {
        await view.invoke('editor_viewport_action', {action});
    }
    await view.waitFor(viewport + '.then(s => s.bookmark?.projection === "orthographic" && s.bookmark.yaw === 0 && s.bookmark.pitch === 0 && s.bookmark.ortho_height < 10)', 'orthographic view framed around both jambs');
    await view.evaluate(`(() => {const bridge = window.__TAURI_INTERNALS__; window.thresholdHits = [];
        const handler = bridge.transformCallback(event => window.thresholdHits.push(event.payload));
        return bridge.invoke('plugin:event|listen', {event: 'editor://viewport-context-menu', target: {kind:'Any'}, handler});})()`);
    await view.send('Page.bringToFront').catch(() => undefined);
    await pointer(pid, image, 'menu-focus');
    const revision = (await view.invoke('editor_snapshot')).revision;
    const points = [];
    const probeX = [-1.55, 1.55];
    for (const [index, x] of probeX.entries()) {
        if (index) {
            await view.waitFor('document.querySelector(\'[role="status"][aria-label="Scene measurement"]\')?.textContent.includes("end point")', 'active ruler prompt');
        }
        const {bookmark} = await view.invoke('editor_viewport_editor_state');
        const native = await pointer(pid, image, 'info');
        const unit = bookmark.ortho_height / native.height;
        const pixel = Math.round(native.width / 2 + (x - bookmark.pivot[0]) / unit);
        const row = Math.round(native.height / 2 + (bookmark.pivot[1] - 1.2) / unit);
        await pointer(pid, image, 'right-click', pixel, row);
        const hit = await view.waitFor(`window.thresholdHits[${index}]`, 'native measurement hit on each linked jamb');
        const point = hit.measurement_position;
        assert.ok(point?.every(Number.isFinite), `No native jamb contact on side ${Math.sign(x)} at ${pixel},${row}`);
        assert.ok(Math.sign(point[0]) === Math.sign(x) && Math.abs(point[0]) >= 1.3 && Math.abs(point[0]) <= 1.8 &&
            Math.abs(point[1] - 1.2) < .15 && Math.abs(point[2] - 1.9) < .025,
            `Expected the vertical jamb face on side ${Math.sign(x)} near y=1.2 and z=1.9; got ${point}`);
        const menuDeadline = Date.now() + 2500;
        while (!(await pointer(pid, image, 'menu-info')).menus.length) {
            assert.ok(Date.now() < menuDeadline, 'Native ruler menu reached');
            await delay(50);
        }
        await pointer(pid, image, index === 0 ? 'menu-start-measurement' : 'menu-measure-to-here');
        points.push(point);
    }
    const ruler = '[role="status"][aria-label="Scene measurement"]';
    const displayed = Number(await view.waitFor(`document.querySelector(${JSON.stringify(ruler)})?.textContent.trim().match(/^Distance (.+) scene units$/)?.[1]`, 'measured threshold width'));
    const distance = Math.hypot(...points[0].map((value, axis) => value - points[1][axis]));
    const expectedSampleDistance = probeX[1] - probeX[0];
    assert.ok(Math.abs(displayed - distance) < .011 && Math.abs(distance - expectedSampleDistance) < .07);
    assert.equal((await view.invoke('editor_snapshot')).revision, revision, 'The ruler does not edit the project');
    return {points, displayed, distance, expectedSampleDistance, clearWidth: 2.6};
}

async function openWorkspace(view, manifest) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`, 'architectural fixture');
    await view.resize(1480, 890);
}

async function edit(view, command) {
    const {revision} = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command}});
    return view.invoke('editor_snapshot');
}

async function save(view) {
    const {revision} = await view.invoke('editor_snapshot');
    const saved = await view.invoke('editor_save_all', {expectedRevision: revision});
    assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty));
}

async function pointer(pid, image, action, ...numbers) {
    const {stdout} = await exec(python, ['-B', nativePointer, String(pid), image, action, ...numbers.map(String)], {timeout: 7000, windowsHide: true});
    const result = JSON.parse(stdout);
    assert.equal(result.pid, pid);
    return result;
}

async function frameIndices(frames) {
    return (await readdir(frames)).filter(name => /^\d+\.ppm$/.test(name)).map(name => Number.parseInt(name, 10));
}

async function measureProjection(frames, prior, {width, height: pixelsHigh}, mode, evidence) {
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
        for (const index of (await frameIndices(frames)).filter(value => value > prior).sort((a, b) => b - a)) {
            const file = await readFile(join(frames, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(file.toString('ascii', 0, 120));
            if (!header || +header[1] !== width || +header[2] !== pixelsHigh || file.length !== header[0].length + width * pixelsHigh * 3) continue;
            await writeFile(join(evidence, `${mode}.ppm`), file);
            const row = Math.floor(pixelsHigh / 2);
            const pixel = column => file.subarray(header[0].length + (row * width + column) * 3,
                header[0].length + (row * width + column + 1) * 3);
            const widths = panels.map(({offset, depth}) => {
                const scale = mode === 'orthographic' ? pixelsHigh / height : pixelsHigh / (2 * Math.tan(camera.vertical_fov / 2) * depth);
                const center = Math.round(width / 2 + offset * scale);
                const value = pixel(center);
                const differs = (other, tolerance) => value.some((channel, i) => Math.abs(channel - other[i]) > tolerance);
                assert.ok(differs(pixel(1), 20) && differs(pixel(width - 2), 20), 'Study panel is visible against the clear color');
                let left = center, right = center;
                while (left > 0 && !differs(pixel(left - 1), 10)) left--;
                while (right < width - 1 && !differs(pixel(right + 1), 10)) right++;
                const measured = right - left + 1;
                assert.ok(Math.abs(measured - 2 * scale) <= 2, `${mode} expected ${2 * scale}, got ${measured}`);
                return measured;
            });
            return {width, height: pixelsHigh, widths, frame: index};
        }
        await delay(75);
    }
    throw new Error(`No rendered Game projection frame in ${frames}`);
}

async function recordRoute(view, pid, image, evidence, path) {
    if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} > details > summary`);
    await view.click(`${tools} button`, {label: 'Record Next Play'});
    await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'armed route recording');
    await view.click('workspace-toolbar button', {label: 'Play'});
    const started = await view.waitFor(viewport + `.then(s => s.settings.view === "game" && s.game_status?.scene_id === ${JSON.stringify(entry)} && s)`, 'route entry');
    await view.waitFor(rendered + '.then(s => s.visible && !s.error && s.draw_calls > 0)', 'rendered Game route');
    await view.send('Page.bringToFront').catch(() => undefined);
    const aperture = await pointer(pid, image, 'menu-focus');
    await pointer(pid, image, 'click', Math.round(aperture.width / 2), Math.round(aperture.height / 2));
    await delay(250);
    await pointer(pid, image, 'route-down');
    try {
        await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(started.game_status.run_id)} &&
            s.game_status.scene_generation === 1 && s.game_status.scene_id === ${JSON.stringify(destination)})`, 'linked threshold route reaches the hall');
    } finally {
        await pointer(pid, image, 'route-up');
    }
    await delay(400);
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'restored architectural project');
    if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} > details > summary`);
    await view.click(`${tools} button`, {label: 'Export Playtest'});
    await choosePlaytestFile(pid, evidence, 'Export Playtest', path);
    const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
    const result = await view.waitFor(playtestStatus(generation) + '.then(s => s.recording === "idle" && s.result)', 'saved route summary');
    const trace = await readJson(path);
    assert.equal(trace.schema_version, 1);
    assert.deepEqual(trace.records.filter(item => item.type === 'checkpoint').map(item => item.name), checkpointOrder);
    assert.deepEqual(result.checkpoints.map(item => item.name), checkpointOrder);
    assert.deepEqual(result.scenes.map(scene => scene.scene_id), [entry, destination]);
    return result;
}

function playtestStatus(generation) {
    return `window.__TAURI_INTERNALS__.invoke('editor_playtest_status', {expectedGeneration:${generation}})`;
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}
