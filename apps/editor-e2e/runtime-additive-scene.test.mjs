import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {copyFile, mkdir, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {focusNativeEditor, packageDirectory, withEditor} from './desktop.mjs';

const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const render = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';

test('Authored additive controls load and unload in Editor Play and the exported Player', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 100_000,
}, async () => {
    let installation, evidence;
    await withEditor('runtime-additive', async ({view, root, pid}) => {
        evidence = root;
        const source = join(root, 'source');
        const manifest = await writeFixture(source);
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Runtime Additive Qualification")',
            'the additive runtime workspace');
        await authorControls(view);
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`${render}.then(s => s.visible && !s.error && s.draw_calls > 0)`, 'the native Play frame');
        const before = await view.waitFor(`${viewport}.then(s => s.settings.view === 'game' && s.game_status?.scene_id === 'main' && s.game_status)`,
            'the persistent Play world');
        assert.deepEqual(before.resident_regions ?? [], []);
        const image = join(packageDirectory, 'game-engine-editor.exe');
        const target = await focusNativeEditor(view, () => native(pid, image, 'menu-focus'));
        await native(pid, image, 'click', Math.round(target.width / 2), Math.round(target.height / 2));
        await press(pid, image, 'route', [], () => view.waitFor(`${viewport}.then(s =>
            ['annex', 'gallery'].every(id => s.game_status?.resident_regions?.includes(id)))`,
            'both regions loaded by one action'));
        await view.waitFor(`${render}.then(s => s.instances === 3 && !s.error)`, 'all three meshes rendered during Play');
        await press(pid, image, 'route', [1], () => view.waitFor(`${viewport}.then(s => s.game_status?.scene_id === 'main' &&
            !s.game_status.resident_regions?.length)`,
            'both regions unloaded by one action'));
        const after = (await view.invoke('editor_viewport_editor_state')).game_status;
        assert.equal(after.run_id, before.run_id);
        assert.equal(after.scene_generation, before.scene_generation);
        await view.waitFor(`${render}.then(s => s.instances === 1 && !s.error)`, 'the persistent mesh remains');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const saved = await view.waitFor(`${snapshot}.then(s => s.mode === 'edit' && !s.dirty && s)`,
            'the unchanged authored scene');
        const destination = join(root, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: saved.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        await rename(source, join(root, 'source-unavailable'));
    }, {openSample: false});
    await playExport(installation.path, evidence);
});

async function authorControls(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    const controls = 'editor-scene-additive-inspector details';
    await view.click(`${controls} summary`, {label: 'Runtime Additive Controls'});
    await view.fill(`${controls} input[role="combobox"]`, 'annex');
    await view.click(`${controls} [role="option"]`, {label: 'scenes/annex.json'});
    await view.fill(`${controls} label:nth-child(1) input`, 'load_annex');
    await view.fill(`${controls} label:nth-child(2) input`, 'unload_annex');
    await view.click(`${controls} button`, {label: 'Apply Controls'});
    await view.waitFor(`${snapshot}.then(s => s.project_dirty && s.project.region_controls?.some(control =>
        control.scene === 'annex' && control.load_action === 'load_annex' && control.unload_action === 'unload_annex'))`,
        'the authored runtime load and unload actions');
    await view.click('dialog[open]:has(editor-scene-additive-inspector) button', {label: 'Close Scene Information'});
    await view.click('workspace-toolbar button', {label: 'Save All'});
    await view.waitFor(`${snapshot}.then(s => !s.project_dirty)`, 'the project controls saved');
}

async function playExport(root, evidence) {
    const image = join(root, 'game.exe');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'ENGINE_LOG_DIR'].map(key => [key, join(evidence, `player-${key}`)]));
    await Promise.all(Object.values(paths).map(path => mkdir(path)));
    const child = spawn(image, [], {cwd: root, windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'], env: {
        ...process.env, ...paths, TMP: paths.TEMP, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1',
    }});
    let log = '';
    child.stderr.setEncoding('utf8').on('data', chunk => log += chunk);
    const exited = new Promise((resolve, reject) => {
        child.once('exit', resolve);
        child.once('error', reject);
    });
    const waitFor = async (condition, label) => {
        const deadline = Date.now() + 18000;
        while (Date.now() < deadline && child.exitCode === null) {
            if (await condition()) return;
            await delay(100);
        }
        throw new Error(`Player did not reach ${label}\n${log.slice(-3500)}`);
    };
    try {
        await waitFor(() => log.includes('"outcome":"presented"'), 'its first presented frame');
        await waitFor(() => native(child.pid, image, 'player-route-focus').then(() => true, () => false), 'foreground');
        const changePair = attached => {
            const offset = log.length;
            const committed = () => ['annex', 'gallery'].every(id =>
                log.includes(`region=${id}, attach=${attached}`, offset));
            return press(child.pid, image, 'player-route', attached ? [] : [1], () =>
                waitFor(committed, attached ? 'both regions loaded' : 'both regions unloaded'));
        };
        await changePair(true);
        await changePair(false);
        await native(child.pid, image, 'player-route-close');
        assert.equal(await Promise.race([exited, delay(8000, 'timeout')]), 0);
    } finally {
        if (child.exitCode === null) child.kill();
        await Promise.race([exited, delay(2000)]);
    }
}

async function press(pid, image, action, args, ready) {
    await native(pid, image, `${action}-down`, ...args);
    try {
        await ready();
    } finally {
        await native(pid, image, `${action}-up`, ...args);
    }
}

async function native(pid, image, action, ...args) {
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), image, action, ...args.map(String),
    ], {timeout: 5000, windowsHide: true});
    const receipt = JSON.parse(stdout);
    assert.equal(receipt.pid, pid);
    return receipt;
}

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'models'].map(dir => mkdir(join(assets, dir), {recursive: true})));
    const scene = (key, x) => ({schema_version: 1, lights: [], bindings: {},
        camera: {position: [1, 3, 9], yaw: 0, pitch: -.23, vertical_fov: .89, near: .1, far: 50},
        entities: [{key, name: key, active: true, transform: {position: [x, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
            components: [{id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer', model_path: 'models/cube.glb'}}]}]});
    const manifest = join(root, 'project.json');
    const project = {schema_version: 1, name: 'Runtime Additive Qualification', startup_scene_id: 'main',
        scenes: ['main', 'annex', 'gallery'].map(id => ({id, asset_path: `scenes/${id}.json`})),
        behaviors: [{scene_id: 'main', behavior: {kind: 'controlled_move', entity: 'player', speed: 0}}],
        world_regions: [
            {world: 'main', scene: 'annex', bounds: {min: [2, -3, -3], max: [6, 3, 3]}, preload_distance: 1, release_distance: 2},
            {world: 'main', scene: 'gallery', bounds: {min: [-1, -3, -3], max: [1, 3, 3]}, preload_distance: 1, release_distance: 2},
        ],
        region_controls: [{scene: 'gallery', load_action: 'load_annex', unload_action: 'unload_annex'}],
        input_profile: {schema_version: 1, movement: {negative_x: 'arrow_left', positive_x: 'arrow_right',
            negative_y: 'arrow_down', positive_y: 'arrow_up'},
        actions: [{id: 'load_annex', key: 'w'}, {id: 'unload_annex', key: 's'}]}};
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(join(assets, 'scenes/main.json'), JSON.stringify(scene('player', -2))),
        writeFile(join(assets, 'scenes/annex.json'), JSON.stringify(scene('annex-cube', 4))),
        writeFile(join(assets, 'scenes/gallery.json'), JSON.stringify(scene('gallery-cube', 0))),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    return manifest;
}
