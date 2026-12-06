import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';
import {writeNormalMapFixture} from './native-normal-map-fixture.mjs';

const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const sceneAsset = 'scenes/normal.json';
const camera = {position: [1.25, 1.5, 10], pitch: 0, yaw: 0, vertical_fov: .95, near: .1, far: 100};
const verticalHeight = 10;
const projections = {
    perspective: null,
    orthographic: {mode: 'orthographic', vertical_height: verticalHeight},
};
const cameraNames = {perspective: 'Perspective Check', orthographic: 'Orthographic Check'};
const panels = [
    {key: 'near-panel', offset: -2.4, depth: 7},
    {key: 'far-panel', offset: 2.8, depth: 14},
];
const modes = ['perspective', 'orthographic'];
const configured = process.platform === 'win32' && packageDirectory && evidenceRoot && screenshotLayer;

test('Named camera projection survives native editing, reopening, and standalone export', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(evidenceRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(evidenceRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(evidenceRoot), 'camera-authoring-'));
    const source = join(evidence, 'source');
    const manifestPath = await writeCameraFixture(source);
    const names = {};
    await withEditor('camera-authoring-edit', async ({view}) => {
        await openProject(view, manifestPath);
        for (const mode of modes) {
            const created = await edit(view, {type: 'create_camera'});
            const [key] = created.selection;
            assert.ok(key && created.document.entities.find(entity => entity.key === key)?.camera);
            await edit(view, {type: 'rename', key, name: cameraNames[mode]});
            await edit(view, {type: 'set_default_game_camera', key});
            await edit(view, {type: 'set_camera', camera});
            names[mode] = key;
        }

        const edited = await edit(view, {type: 'set_camera', camera: {...camera, projection: projections.orthographic}});
        assertNamedCameras(edited.document, names);
        const undone = await edit(view, {type: 'undo'});
        assert.equal(namedCamera(undone.document, names.orthographic).camera.settings.lens.projection, undefined);
        assertPosition(namedCamera(undone.document, names.orthographic).transform.position);
        const redone = await edit(view, {type: 'redo'});
        assertNamedCameras(redone.document, names);
        await save(view, redone.revision);
    }, {openSample: false});

    const results = {};
    for (const mode of modes) {
        const frames = join(evidence, `editor-${mode}-frames`);
        await mkdir(frames);
        await withEditor(`camera-authoring-${mode}`, async ({view}) => {
            const reopened = await openProject(view, manifestPath);
            assertNamedCameras(reopened.document, names);
            if (reopened.document.default_game_camera !== names[mode]) {
                const selected = await edit(view, {type: 'set_default_game_camera', key: names[mode]});
                await save(view, selected.revision);
            }

            await view.evaluate('location.replace("/editor"); true');
            await view.waitFor('document.querySelector("editor-workspace")', 'the camera authoring workspace');
            await view.resize(1420, 840);
            await view.waitFor(viewport + '.then(s => s.visible && s.draw_calls > 0)', 'a native Scene frame');
            const previous = Math.max(-1, ...await frameIndices(frames));
            await view.click('workspace-toolbar button', {label: 'Play'});
            await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'Play mode');
            await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")' +
                '.then(s => s.settings.view === "game")', 'the Game viewport');
            await delay(500);
            const surface = await view.waitFor(viewport + '.then(s => s.visible && !s.error && ' +
                's.width > 0 && s.height > 0 && s.draw_calls > 0 && s)', 'the rendered Game viewport');
            const frame = await captureFrame(frames, previous, surface);
            await writeFile(join(evidence, `editor-${mode}.ppm`), frame.bytes);
            const editor = measureFrame(frame, mode, 'Editor Play');

            await view.click('workspace-toolbar button', {label: 'Stop'});
            const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Stop Play');
            const destination = join(evidence, `export-${mode}`);
            await mkdir(destination);
            const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
            const installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
            await assertSavedProject(installed.path, mode, names);
            results[mode] = {editor, exportPath: installed.path};
        }, {openSample: false, environment: captureEnvironment(frames, '0-63')});
    }

    // Move only the disposable source under the evidence folder. Both installed Players must resolve their own data.
    const sourcePath = await realpath(source);
    assert.equal(relative(evidence, sourcePath), 'source');
    await rename(sourcePath, join(evidence, 'source-unavailable'));
    const bundledPlayer = await readFile(join(packageDirectory, 'release', 'player', 'game.exe'));
    for (const mode of modes) {
        const executable = join(results[mode].exportPath, 'game.exe');
        assert.ok((await readFile(executable)).equals(bundledPlayer), 'Export contains the matching packaged Player');
        const frames = join(evidence, `player-${mode}-frames`);
        const independentCwd = join(evidence, `player-${mode}-cwd`);
        await Promise.all([mkdir(frames), mkdir(independentCwd)]);
        const appPaths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
            .map(key => [key, join(independentCwd, key.toLowerCase())]));
        await Promise.all(Object.values(appPaths).map(path => mkdir(path)));
        const startup = await promisify(execFile)(executable, ['--smoke-test'], {
            cwd: independentCwd, timeout: 45_000, windowsHide: true,
            env: {...process.env, ...appPaths, ...captureEnvironment(frames, '0-7')},
        });
        assert.match(startup.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
        const frame = await captureFrame(frames);
        await writeFile(join(evidence, `player-${mode}.ppm`), frame.bytes);
        const player = measureFrame(frame, mode, 'Standalone Player');
        const editor = results[mode].editor;
        player.panelWidths.forEach((width, index) => {
            assert.ok(Math.abs(width / player.height - editor.panelWidths[index] / editor.height) <= .01,
                `${mode} panel ${index} has the same normalized width in both hosts`);
        });
        results[mode].player = player;
    }

    await writeFile(join(evidence, 'camera-authoring-report.json'), JSON.stringify({camera, verticalHeight, panels, names, results}, null, 2) + '\n');
    console.log('Camera authoring qualification evidence: ' + evidence);
});

async function writeCameraFixture(source) {
    const manifestPath = await writeNormalMapFixture(source);
    const path = join(source, 'assets', sceneAsset);
    const scene = JSON.parse(await readFile(path, 'utf8'));
    const flat = scene.entities.find(entity => entity.key === 'flat');
    assert.ok(flat);
    scene.entities = panels.map(({key, offset, depth}) => ({
        ...flat, key, name: key,
        transform: {position: [camera.position[0] + offset, camera.position[1], camera.position[2] - depth],
            rotation: [0, 0, 0], scale: [1, .75, 1]},
    }));
    scene.camera = camera;
    scene.lights = [];
    scene.environment.ambient_linear = [1, 1, 1];
    await writeFile(path, JSON.stringify(scene));
    return manifestPath;
}

function openProject(view, manifestPath) {
    return view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
}

async function edit(view, command) {
    const {revision} = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command}});
    return view.invoke('editor_snapshot');
}

async function save(view, expectedRevision) {
    const saved = await view.invoke('editor_save_all', {expectedRevision});
    assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty), 'Save commits authored data');
}

function namedCamera(scene, key) {
    const entity = scene.entities.find(value => value.key === key);
    assert.ok(entity, `Missing named camera ${key}`);
    return entity;
}

function assertPosition(position) {
    position.forEach((value, index) => assert.ok(Math.abs(value - camera.position[index]) < 1e-6));
}

function assertNamedCameras(scene, names) {
    for (const mode of modes) {
        const entity = namedCamera(scene, names[mode]);
        const settings = entity.camera.settings;
        assert.equal(entity.name, cameraNames[mode]);
        assertPosition(entity.transform.position);
        assert.ok(entity.transform.rotation.every(value => Math.abs(value) < 1e-6), 'Preserve the authored orientation');
        assert.equal(settings.rig.mode, 'fixed');
        for (const member of ['vertical_fov', 'near', 'far']) {
            assert.ok(Math.abs(settings.lens[member] - camera[member]) < 1e-6, `Preserve the authored ${member}`);
        }
        assert.deepEqual(settings.lens.projection ?? null, projections[mode]);
    }
}

async function assertSavedProject(path, activeMode, names) {
    const scene = JSON.parse(await readFile(join(path, 'assets', sceneAsset), 'utf8'));
    assert.equal(scene.default_game_camera, names[activeMode]);
    const projected = {...scene, entities: modes.map(mode => {
        const record = namedCamera(scene, names[mode]);
        const component = record.components.find(value => value.data.kind === 'camera');
        assert.ok(component?.enabled, `${mode} camera component is packaged and enabled`);
        assert.equal(Object.hasOwn(component.data.settings.lens, 'projection'), mode === 'orthographic');
        return {...record, camera: {settings: component.data.settings}};
    })};
    assertNamedCameras(projected, names);
}

function captureEnvironment(frames, numbers) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: numbers};
}

async function frameIndices(directory) {
    return (await readdir(directory)).filter(file => /^\d+\.ppm$/.test(file)).map(file => Number.parseInt(file, 10));
}

async function captureFrame(directory, previous = -1, expectedSurface) {
    const deadline = Date.now() + 5_000;
    while (Date.now() < deadline) {
        const indices = (await frameIndices(directory)).filter(index => index > previous).sort((a, b) => b - a);
        for (const index of indices) {
            const bytes = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]);
            const height = Number(header[2]);
            if (expectedSurface && (width !== expectedSurface.width || height !== expectedSurface.height)) continue;
            if (bytes.length !== header[0].length + width * height * 3) continue;
            return {index, width, height, bytes, pixels: bytes.subarray(header[0].length)};
        }
        await delay(75);
    }
    throw new Error(`No new complete Vulkan frame in ${directory}`);
}

function measureFrame({index, width, height, pixels}, mode, host) {
    const row = Math.floor(height / 2);
    const pixel = column => pixels.subarray((row * width + column) * 3, (row * width + column + 1) * 3);
    const panelWidths = panels.map(({key, offset, depth}) => {
        const scale = mode === 'orthographic' ? height / verticalHeight : height / (2 * Math.tan(camera.vertical_fov / 2) * depth);
        const center = Math.round(width / 2 + offset * scale);
        assert.ok(center > 1 && center < width - 2, `${host} ${mode} ${key} is on screen`);
        const foreground = pixel(center);
        const differs = (sample, tolerance) => foreground.some((value, channel) => Math.abs(value - sample[channel]) > tolerance);
        assert.ok(differs(pixel(1), 20) && differs(pixel(width - 2), 20), `${host} ${mode} ${key} contrasts with the background`);
        let left = center;
        let right = center;
        while (left > 0 && !differs(pixel(left - 1), 10)) left--;
        while (right < width - 1 && !differs(pixel(right + 1), 10)) right++;
        const measured = right - left + 1;
        assert.ok(Math.abs(measured - 2 * scale) <= 2, `${host} ${mode} ${key}: expected ${2 * scale} px, measured ${measured} px`);
        return measured;
    });
    if (mode === 'orthographic') {
        assert.ok(Math.abs(panelWidths[0] - panelWidths[1]) <= 2, `${host} orthographic width is independent of depth`);
    } else {
        assert.ok(panelWidths[0] > 1.8 * panelWidths[1], `${host} perspective reduces apparent width with depth`);
    }
    return {frame: index, width, height, panelWidths};
}
