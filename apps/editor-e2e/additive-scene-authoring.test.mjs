import assert from 'node:assert/strict';
import {copyFile, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const panel = 'editor-scene-additive-inspector';
const info = 'dialog[open]:has(editor-scene-additive-inspector)';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const render = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';

test('Additive Scene View renders references and keeps unsaved drafts with the active edit target', {
    skip: process.platform !== 'win32' || !packageDirectory ? 'Requires packaged Windows Editor' : false,
    timeout: 110_000,
}, async () => {
    await withEditor('additive-scene-authoring', async ({view, root}) => {
        const {manifest, main, second} = await writeFixture(root);
        const originals = await Promise.all([manifest, main, second].map(path => readFile(path)));
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes('Additive Qualification')`, 'additive project');

        await openInformation(view);
        const picker = `${panel} input[role="combobox"]`;
        await view.waitFor(`!document.querySelector(${JSON.stringify(picker)})?.disabled`, 'the scene picker');
        await view.fill(picker, 'second');
        await view.click(`${panel} [role="option"]`, {label: 'scenes/second.json'});
        await view.click(`${panel} button`, {label: 'Add to View'});
        await view.waitFor(`document.querySelector('${panel} [aria-label="Scenes in view"]')?.innerText.includes('scenes/second.json')`, 'the second scene added');
        await view.click(`${info} button`, {label: 'Close Scene Information'});
        await view.waitFor(`${viewport}.then(s => s.additive_preview?.loaded.includes('second') && !s.neighbor_preview?.enabled)`, 'native overlay geometry loaded independently of world neighbors');
        await view.waitFor(`${render}.then(s => s.visible && !s.error && s.instances === 2)`, 'both scene meshes in the native render frame');
        let current = await view.invoke('editor_snapshot');
        assert.equal(current.active_scene_id, 'main');
        assert.equal(current.document.entities.find(entity => entity.key === 'shared-cube').name, 'Main cube');

        await view.invoke('editor_execute_incremental', {request: {
            expected_revision: current.revision, command: {type: 'select', keys: ['moving-group']},
        }});
        await openInformation(view);
        await view.click(`${panel} li:has([title="scenes/second.json"]) button`, {label: 'Move Selection Here'});
        await view.waitFor(`${snapshot}.then(s => !s.document.entities.some(e => e.key === 'moving-group') && s.scenes.every(scene => scene.dirty))`,
            'both drafts changed by one scene transfer');
        await view.click(`${info} button`, {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(`${snapshot}.then(s => s.document.entities.some(e => e.key === 'moving-group') && s.scenes.every(scene => !scene.dirty))`,
            'one undo restores both scene drafts');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        current = await view.waitFor(`${snapshot}.then(s => !s.document.entities.some(e => e.key === 'moving-group') && s)`,
            'redo transfers the group again');

        await renameCube(view, current, 'Main draft cube');
        await openInformation(view);
        await view.click(`${panel} li:has([title="scenes/second.json"]) button`, {label: 'Edit Scene'});
        await view.click('dialog[open]:has(.switch-prompt) button', {label: 'Keep Edits and Open'});
        current = await view.waitFor(`${snapshot}.then(s => s.active_scene_id === 'second' && s)`, 'second scene is the edit target');
        assert.equal(current.document.entities.find(entity => entity.key === 'shared-cube').name, 'Second cube');
        assert.ok(current.scenes.find(scene => scene.id === 'main').dirty);
        await renameCube(view, current, 'Second draft cube');

        if (await view.evaluate(`!!document.querySelector(${JSON.stringify(info)})`)) {
            await view.click(`${info} button`, {label: 'Close Scene Information'});
        }
        await view.waitFor(`${viewport}.then(s => s.additive_preview?.loaded.includes('main'))`, 'the outgoing unsaved scene becomes the visible reference');
        await openInformation(view);
        await view.click(`${panel} li:has([title="scenes/main.json"]) button`, {label: 'Remove'});
        await view.waitFor(`!document.querySelector('${panel} [aria-label="Scenes in view"]')?.innerText.includes('scenes/main.json')`, 'reference removed');
        await view.click(`${info} button`, {label: 'Close Scene Information'});
        await view.waitFor(`${viewport}.then(s => !s.additive_preview)`, 'native overlay released');
        await view.waitFor(`${render}.then(s => s.visible && !s.error && s.instances === 1)`, 'only the active scene mesh in the native render frame');
        current = await view.invoke('editor_snapshot');
        assert.equal(current.active_scene_id, 'second');
        assert.ok(current.scenes.every(scene => scene.dirty));
        assert.deepEqual(await Promise.all([manifest, main, second].map(path => readFile(path))), originals);

        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty))`, 'both separate scene drafts saved');
        const [savedMain, savedSecond] = await Promise.all([main, second].map(async path => JSON.parse(await readFile(path, 'utf8'))));
        assert.equal(savedMain.entities.find(entity => entity.key === 'shared-cube').name, 'Main draft cube');
        assert.equal(savedSecond.entities.find(entity => entity.key === 'shared-cube').name, 'Second draft cube');
        assert.ok(!savedMain.entities.some(entity => entity.key === 'moving-group'));
        assert.deepEqual(savedSecond.entities.find(entity => entity.key === 'moving-group').transform.position, [-1, 1, 0]);
        assert.deepEqual(await readFile(manifest), originals[0]);
    }, {openSample: false});
});

async function openInformation(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.waitFor(`document.querySelector('${panel} li')`, 'the additive scene inspector');
}

async function renameCube(view, current, name) {
    await view.invoke('editor_execute_incremental', {request: {
        expected_revision: current.revision,
        command: {type: 'rename', key: 'shared-cube', name},
    }});
    await view.waitFor(`${snapshot}.then(s => s.dirty && s.document.entities.some(e => e.name === ${JSON.stringify(name)}))`, 'the scene draft rename');
}

async function writeFixture(root) {
    const assets = join(root, 'assets');
    const camera = {position: [3, 5, 9], pitch: -.43, yaw: .25, vertical_fov: .87, near: .1, far: 55};
    const cube = (name, x, color) => ({key: 'shared-cube', name, active: true,
        transform: {position: [x, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        components: [{id: 'display', schema_version: 1, enabled: true,
            data: {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: color}}}]});
    const scene = (...entities) => ({schema_version: 8, camera, lights: [], bindings: {}, entities});
    const group = {key: 'moving-group', name: 'Moving group', active: true, parent: 'shared-cube',
        transform: {position: [0, 1, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}, components: []};
    const manifest = join(root, 'project.json');
    const main = join(assets, 'scenes/main.json');
    const second = join(assets, 'scenes/second.json');
    const project = {schema_version: 3, name: 'Additive Qualification', startup_scene_id: 'main',
        scenes: [{id: 'main', asset_path: 'scenes/main.json'}, {id: 'second', asset_path: 'scenes/second.json'}]};
    await Promise.all(['models', 'scenes'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(main, JSON.stringify(scene(cube('Main cube', -1, [1, .4, .3, 1]), group))),
        writeFile(second, JSON.stringify(scene(cube('Second cube', 1, [.3, .7, 1, 1])))),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    return {manifest, main, second};
}
