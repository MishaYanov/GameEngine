import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const projectName = 'Bulk Mesh Setup';
const scenePath = 'scenes/court.json';
const modelPath = 'models/cube.glb';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const controls = 'inspector-panel editor-batch-mesh-setup';
const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const configured = process.platform === 'win32' && packageDirectory && outputRoot;
const keys = ['arch', 'pillar'];
const rgb = [32 / 255, 96 / 255, 192 / 255];
const execute = promisify(execFile);

test('Bulk Mesh Setup applies material and collision in one Undo and survives independent export', {
    skip: configured ? false : 'Set the packaged Windows Editor and isolated test output root',
    timeout: 150_000,
}, async () => {
    let evidence, source, initial, applied, installed;
    await withEditor('mesh-setup-authoring', async ({view, root}) => {
        evidence = root;
        source = join(root, 'source');
        const manifest = await fixture(source);
        await openProject(view, manifest);
        await view.resize(1280, 768);
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.instances >= 3)',
            'the three loaded mesh instances');

        const row = key => `scene-entities-panel [role="treeitem"][data-key="${key}"]`;
        await view.click(row(keys[0]));
        await view.waitFor(`${snapshot}.then(s => s.selection.join() === 'arch')`, 'the first mesh selected');
        const point = await view.waitFor(`(() => {
            const first = document.querySelector('${row(keys[0])}');
            const second = document.querySelector('${row(keys[1])}');
            if (first?.getAttribute('aria-selected') !== 'true' || !second || second.disabled) return null;
            const box = second.getBoundingClientRect();
            return {x: box.left + box.width / 2, y: box.top + box.height / 2};
        })()`, 'the settled hierarchy selection');
        for (const type of ['mousePressed', 'mouseReleased']) {
            await view.send('Input.dispatchMouseEvent', {...point, type, button: 'left', modifiers: 2, clickCount: 1});
        }
        const selected = await view.waitFor(`${snapshot}.then(s => s.selection.join() === 'arch,pillar' && s)`, 'both mesh objects selected');
        assert.equal(selected.can_undo, false);
        initial = sceneRecords(selected.document);

        await view.click(`${controls} label:first-of-type input[type=checkbox]`);
        await view.waitFor(`document.querySelector('${controls} input[type=color]') !== null`, 'the common base color input');
        await view.evaluate(`(() => { const input = document.querySelector('${controls} input[type=color]');
            input.value = '#2060c0'; input.dispatchEvent(new Event('input', {bubbles: true})); })()`);
        await view.click(`${controls} label:last-of-type input[type=checkbox]`);
        await view.click(`${controls} button`, {label: 'Apply Mesh Setup'});
        const completed = await view.waitFor(`${snapshot}.then(s => s.dirty && s.can_undo && !s.transaction &&
            s.document.entities.some(entity => entity.key === 'arch' && entity.collider?.kind === 'oriented_box') && s)`, 'the authoritative bulk change');
        applied = sceneRecords(completed.document);
        for (const key of keys) {
            const {base_color_factor: color, pbr} = applied[key].mesh.data.material;
            assert.ok(rgb.every((channel, index) => Math.abs(channel - color[index]) < 1e-6));
            assert.equal(color[3], initial[key].mesh.data.material.base_color_factor[3]);
            assert.deepEqual(pbr, initial[key].mesh.data.material.pbr);
            assert.deepEqual(applied[key].transform, initial[key].transform);
            for (const field of ['model_path', 'asset_id', 'mesh_id', 'mesh_index']) {
                assert.equal(applied[key].mesh.data[field], initial[key].mesh.data[field]);
            }
        }
        assert.equal(applied.arch.collider.data.collider.kind, 'oriented_box');
        assert.deepEqual(applied.arch.collider.data.collider.offset, [0, 0, 0]);
        assert.deepEqual(applied.arch.collider.data.collider.half_extents, [.5, .5, .5]);
        assert.deepEqual(applied.pillar.collider, initial.pillar.collider);
        assert.deepEqual(applied.spare, initial.spare);

        await view.click('workspace-toolbar button', {label: 'Undo'});
        const undone = await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.can_undo && s.can_redo && s)`, 'both changes undone together');
        assert.deepEqual(sceneRecords(undone.document), initial);
        await view.click('workspace-toolbar button', {label: 'Redo'});
        const redone = await view.waitFor(`${snapshot}.then(s => s.dirty && s.can_undo && !s.can_redo && s)`, 'both changes restored together');
        assert.deepEqual(sceneRecords(redone.document), applied);
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.transaction)`, 'the bulk edit saved');
        assert.deepEqual(sceneRecords(await readJson(join(source, 'assets', scenePath))), applied);
    }, {openSample: false});

    await withEditor('mesh-setup-reopen', async ({view}) => {
        await openProject(view, join(source, 'project.json'));
        const reopened = await view.invoke('editor_snapshot');
        assert.deepEqual(sceneRecords(reopened.document), applied);
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const prepared = await view.invoke('editor_prepare_project_build', {expectedRevision: reopened.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: prepared.build_id});
    }, {openSample: false});

    assert.deepEqual(sceneRecords(await readJson(join(installed.path, 'assets', scenePath))), applied);
    await rename(source, join(evidence, 'source-unavailable'));
    const player = join(installed.path, 'game.exe');
    const playerSha256 = await sha256(player);
    assert.equal(playerSha256, await sha256(join(packageDirectory, 'release/player/game.exe')));
    const cwd = join(evidence, 'independent-player');
    const environment = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(variable => [variable, join(cwd, variable.toLowerCase())]));
    await Promise.all(Object.values(environment).map(path => mkdir(path, {recursive: true})));
    const {stdout} = await execute(player, ['--smoke-test'], {cwd, env: {...process.env, ...environment}, timeout: 60_000, windowsHide: true});
    assert.match(stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    await writeFile(join(evidence, 'bulk-mesh-setup-report.json'), JSON.stringify({
        editor_sha256: await sha256(join(packageDirectory, 'game-engine-editor.exe')), player_sha256: playerSha256,
        applied, undo_redo: 'one command restored both selected objects', exportPath: installed.path,
        independent_player: stdout.trim(),
    }, null, 2) + '\n');
    console.log(`Bulk Mesh Setup qualification evidence: ${evidence}`);
});

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`,
        'the disposable mesh setup workspace');
}

async function fixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    const mesh = (key, x, collider) => ({key, name: key, transform: {position: [x, 0, 0], rotation: [0, .3, 0], scale: [1, 1, 1]},
        components: [
            {id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer', model_path: modelPath,
                material: {base_color_factor: [.5, .4, .3, key === 'pillar' ? .7 : 1], pbr: {roughness: .62}}}},
            ...collider ? [{id: 'collider', schema_version: 1, enabled: true, data: {kind: 'collider', collider}}] : [],
        ]});
    const scene = {schema_version: 8, entities: [mesh('arch', -2), mesh('pillar', 0, {kind: 'sphere', radius: .7, offset: [0, 0, 0]}), mesh('spare', 2)],
        bindings: {}, lights: [], camera: {position: [0, 1.5, 7], yaw: 0, pitch: -.15, vertical_fov: .8, near: .1, far: 40}};
    const manifest = join(root, 'project.json');
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, modelPath)),
        writeFile(join(assets, scenePath), JSON.stringify(scene)),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: projectName, startup_scene_id: 'court', fixed_hz: 60,
            max_catchup_steps: 8, scenes: [{id: 'court', asset_path: scenePath}], behaviors: []})),
    ]);
    return manifest;
}

function sceneRecords(scene) {
    return Object.fromEntries(scene.entities.filter(entity => [...keys, 'spare'].includes(entity.key)).map(entity => {
        const components = entity.components ?? entity.component_views;
        return [entity.key, {transform: entity.transform, mesh: components.find(record => record.data.kind === 'mesh_renderer'),
            collider: components.find(record => record.data.kind === 'collider') ?? null}];
    }));
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}

async function sha256(path) {
    return createHash('sha256').update(await readFile(path)).digest('hex');
}
