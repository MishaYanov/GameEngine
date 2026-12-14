import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {copyFile, readFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const execute = promisify(execFile);
const picker = fileURLToPath(new URL('./native-project-picker.ps1', import.meta.url));
const cube = fileURLToPath(new URL('../headless/tests/fixtures/primitive-workshop/assets/models/primitives/v1/cube.glb', import.meta.url));
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const toolbar = 'workspace-toolbar button';

test('Assets imports a GLB through the picker and the Scene duplicates and deletes with Undo', {
    skip: process.platform !== 'win32' || !packageDirectory,
    timeout: 100_000,
}, () => withEditor('import-and-edit', async ({view, root, pid}) => {
    const projectName = 'Assets Qualification';
    const assetName = 'qualification-stone.glb';
    const source = join(root, assetName);
    const assetsRoot = join(root, projectName, 'assets');
    await copyFile(cube, source);
    await view.resize(1480, 900);
    await view.fill('#project-name', projectName);
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type="submit"]');
    await view.waitFor(snapshot + '.then(s => !!s.active_scene_id)', 'the created project');
    await view.openAssets();
    await view.click('button.import-trigger', {label: 'Import'});
    await view.click('#asset-import-options:popover-open button', {label: 'Import GLB…'});
    await execute('powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-File', picker,
        '-EditorProcessId', String(pid), '-EditorExecutable', join(packageDirectory, 'game-engine-editor.exe'),
        '-Picker', 'glb', '-FixtureRoot', root, '-Selection', source], {windowsHide: true, timeout: 20_000});
    await view.waitFor('document.querySelector(\'dialog[open] input[placeholder="asset.glb"]\')?.value === ' +
        JSON.stringify(assetName), 'review of the imported GLB destination');
    await view.click('dialog[open] button', {label: 'Apply Asset Operation'});
    await view.waitFor('!document.querySelector("dialog[open]")', 'the committed import');
    await view.openAssets();
    await view.click('editor-assets-panel li[title=' + JSON.stringify(assetName) + '] button');
    const catalog = JSON.parse(await readFile(join(assetsRoot, 'asset-catalog.json'), 'utf8'));
    assert.ok(catalog.assets.some(asset => asset.path === assetName && asset.id));
    assert.ok((await readFile(join(assetsRoot, assetName))).length > 0);

    await view.click('scene-entities-panel button[aria-label="Create Object"]');
    await view.click('[role="menuitem"]', {label: 'Cube'});
    const original = await view.waitFor(snapshot + '.then(s => s.document.entities.find(e => e.key === s.selection[0] && e.name === "Cube")?.key)',
        'the selected cube');
    await view.click(toolbar, {label: 'Duplicate'});
    const duplicate = await view.waitFor(snapshot + '.then(s => s.selection[0] !== ' + JSON.stringify(original) + ' && s.selection[0])',
        'the selected duplicate');
    const present = key => snapshot + '.then(s => s.document.entities.some(e => e.key === ' + JSON.stringify(key) + '))';
    assert.equal(await view.evaluate(present(original)), true);
    await view.click(toolbar, {label: 'Delete'});
    await view.waitFor(present(duplicate) + '.then(found => !found)', 'the duplicate deleted');
    await view.click(toolbar, {label: 'Undo'});
    await view.waitFor(present(duplicate), 'Undo restores the duplicate');
    await view.click(toolbar, {label: 'Redo'});
    await view.waitFor(present(duplicate) + '.then(found => !found)', 'Redo removes the duplicate');
    await view.click(toolbar, {label: 'Save Scene'});
    await view.waitFor(snapshot + '.then(s => !s.dirty)', 'the saved scene');
    const manifest = JSON.parse(await readFile(join(root, projectName, 'project.json'), 'utf8'));
    const scene = manifest.scenes.find(entry => entry.id === manifest.startup_scene_id);
    const document = JSON.parse(await readFile(join(assetsRoot, scene.asset_path), 'utf8'));
    assert.equal(document.entities.some(e => e.key === original), true);
    assert.equal(document.entities.some(e => e.key === duplicate), false);
}, {openSample: false}));
