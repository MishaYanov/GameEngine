import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, readdir, rename, stat, writeFile} from 'node:fs/promises';
import {basename, join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const projectName = 'GLB Pack Authoring Fixture';
const relativeScene = 'scenes/main.json';
const dependentProp = 'props/pack-dependent.json';
const packModels = [
    {filename: 'crate.glb', primitive: 'cube'},
    {filename: 'lamp.glb', primitive: 'sphere'},
    {filename: 'pillar.glb', primitive: 'capsule'},
    {filename: 'stage.glb', primitive: 'plane'},
];

const placementX = index => (index - (packModels.length - 1) / 2) * 1.4;
const destination = 'models/kit';
const prefix = 'workshop-';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const toolbar = 'workspace-toolbar button';
const dialog = 'editor-glb-pack-import dialog[open]';
const picker = fileURLToPath(new URL('./playtest-file-dialog.py', import.meta.url));
const nativePickerTitle = 'Choose static GLB pack files';
const isolatedProject = {openSample: false};
const execute = promisify(execFile);

test('Assets reviews, imports, and recovers a GLB reimport pack with Scene and Prop dependents', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the current packaged Windows Editor and isolated output root' : false,
    timeout: 180_000,
}, async () => {
    let fixture;
    let imported;
    let propInstanceKey;
    await withEditor('glb-pack-authoring', async ({view, root, pid}) => {
        fixture = await writeFixture(root);
        await openProject(view, fixture.manifest);
        await view.resize(1480, 900);
        await view.openAssets();

        await view.invoke('editor_assets');
        const originalCatalog = await readOptional(fixture.catalog);
        await choosePack(view, pid, root, [fixture.sources[0], fixture.broken]);
        await reviewPack(view);
        await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
            .includes('Resolve the listed issues and review again.')`, 'the atomic invalid pack rejection');
        const rejected = await readReviewRows(view);
        assert.equal(rejected.length, 2);
        assert.ok(rejected.find(row => row.source === 'broken.glb')?.error, 'the invalid GLB has an individual error');
        assert.match(rejected.find(row => row.source === 'crate.glb')?.result ?? '', /^Ready/);
        assert.equal(await view.evaluate(`Array.from(document.querySelectorAll(${JSON.stringify(`${dialog} button`)}))
            .some(button => button.textContent.trim() === 'Import Pack' && !button.matches(':disabled'))`), false);
        assert.deepEqual(await readdir(fixture.target), []);
        assert.deepEqual(await readOptional(fixture.catalog), originalCatalog);
        await view.click(`${dialog} button`, {label: 'Close Import Static GLB Pack'});
        await view.waitFor(`!document.querySelector(${JSON.stringify(dialog)})`, 'the rejected pack closed');

        await choosePack(view, pid, root, fixture.sources);
        const preset = {name: 'Workshop models', destination_folder: destination, name_prefix: prefix};
        await fillPackField(view, 'Destination folder', destination);
        await fillPackField(view, 'Name prefix', prefix);
        await fillPackField(view, 'Preset name', preset.name);
        await view.click(`${dialog} button`, {label: 'Save Preset'});
        await view.waitFor(`${snapshot}.then(s => s.project_dirty &&
            s.project.static_glb_import_presets?.some(p => p.name === ${JSON.stringify(preset.name)}))`,
        'the saved import preset draft');
        await selectPreset(view, '');
        await fillPackField(view, 'Name prefix', 'temporary-');
        await selectPreset(view, preset.name);
        await view.waitFor(`document.querySelector(${JSON.stringify(`${dialog} input[placeholder="Optional"]`)})
            ?.value === ${JSON.stringify(prefix)}`, 'the saved prefix reapplied');
        await view.click(`${dialog} button`, {label: 'Review Pack'});
        await view.waitFor(`document.querySelectorAll(${JSON.stringify(`${dialog} tbody tr`)}).length === ${fixture.sources.length}`,
            'all reviewed models');
        const paths = fixture.sources.map(source => `${destination}/${prefix}${basename(source)}`);
        const reviewed = await readReviewRows(view);
        assert.deepEqual(reviewed.map(row => row.destination).sort(), paths.toSorted());
        assert.ok(reviewed.every(row => !row.error));
        assert.deepEqual(await readdir(fixture.target), []);
        await view.click(`${dialog} button`, {label: 'Import Pack'});
        await view.waitFor(`document.querySelector("editor-glb-pack-import [role=status]")?.textContent
            .includes("Imported ${fixture.sources.length} GLB models.")`, 'the completed GLB pack import');
        await view.waitFor(`!document.querySelector(${JSON.stringify(dialog)})`, 'the completed pack dialog closed');

        const catalog = await readJson(fixture.catalog);
        imported = await Promise.all(paths.map(async (path, index) => {
            const asset = catalog.assets.find(entry => entry.path === path);
            assert.ok(asset?.id && asset.meshes?.[0]?.identity?.id, `registered asset and first mesh for ${path}`);
            const fingerprint = await hashFile(fixture.sources[index]);
            assert.equal(await hashFile(join(fixture.assets, path)), fingerprint);
            return {path, assetId: asset.id, meshId: asset.meshes[0].identity.id, fingerprint};
        }));
        assert.equal(new Set(imported.map(asset => asset.assetId)).size, fixture.sources.length);

        await view.openAssets();
        const edits = [];
        for (const [index, asset] of imported.entries()) {
            await view.fill('input[aria-label="Search Assets"]', basename(asset.path));
            await view.click(`editor-assets-panel button[data-asset-id=${JSON.stringify(asset.assetId)}]`);
            await view.click('editor-assets-panel button', {label: 'Add to Scene'});
            const key = await view.waitFor(`${snapshot}.then(s => s.document.entities.find(entity =>
                entity.asset_id === ${JSON.stringify(asset.assetId)} && entity.mesh_id === ${JSON.stringify(asset.meshId)})?.key)`,
                `the placed model ${asset.path}`);
            asset.sceneKey = key;
            edits.push({key, transform: {position: [placementX(index), 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}});
        }
        const {revision} = await view.invoke('editor_snapshot');
        await view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command: {
            type: 'set_transforms', space: 'local', snap: false, edits,
        }}});
        const prop = await createDependentProp(view, fixture, edits.map(edit => edit.key));
        assertPrefabReferences(await readJson(join(fixture.assets, dependentProp)), imported);
        const propBytes = await readFile(join(fixture.assets, dependentProp));
        await reimportPack(view, pid, root, fixture, imported);
        assert.deepEqual(await readFile(join(fixture.assets, dependentProp)), propBytes);
        const afterReimport = await view.invoke('editor_snapshot');
        propInstanceKey = afterReimport.document.entities.find(entity =>
            entity.linked_prefab?.source.source_id === prop.id)?.key;
        assert.ok(propInstanceKey, 'the linked Prop instance remains after reimport');
        assertPlacements((await view.invoke('editor_snapshot')).document, imported);
        await view.click(toolbar, {label: 'Save All'});
        await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.project_dirty)`, 'the scene model and linked Prop placements saved');
    }, isolatedProject);

    let installed;
    let playerRoot;
    await withEditor('glb-pack-reopen', async ({view, root}) => {
        playerRoot = root;
        await openProject(view, fixture.manifest);
        const reopened = await view.invoke('editor_snapshot');
        assert.deepEqual(reopened.project.static_glb_import_presets, [{
            name: 'Workshop models', destination_folder: destination, name_prefix: prefix,
        }]);
        assertPlacements(reopened.document, imported);
        await view.click(toolbar, {label: 'Play'});
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s => s.settings.view === "game")',
            'the native Game view');
        await view.waitFor(`${viewport}.then(s => s.visible && !s.error && s.instances >= ${packModels.length * 2})`, 'the Scene and linked Prop models render in Play');
        await view.click(toolbar, {label: 'Stop'});
        const stopped = await view.waitFor(`${snapshot}.then(s => s.mode === "edit" && !s.dirty && s)`, 'Play stopped with the saved placements');
        assert.deepEqual(stopped.document, reopened.document);
        const exportRoot = join(root, 'export');
        await mkdir(exportRoot);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination: exportRoot});
        installed = (await view.invoke('editor_finish_project_build', {buildId: build.build_id})).path;
    }, isolatedProject);

    const exportedAssets = join(installed, 'assets');
    const exportedScene = await readJson(join(exportedAssets, relativeScene));
    const exportedCatalog = await readJson(join(exportedAssets, 'asset-catalog.json'));
    const exportedProp = exportedScene.entities.find(entity => entity.key === propInstanceKey);
    assert.ok(exportedProp, 'the standalone scene retains the linked Prop anchor');
    for (const asset of imported) {
        const rendersAsset = entity => entity?.components?.some(({data}) =>
            data.kind === 'mesh_renderer' && data.asset_id === asset.assetId && data.mesh_id === asset.meshId);
        assert.ok(rendersAsset(exportedScene.entities.find(entity => entity.key === asset.sceneKey)), asset.path);
        assert.ok(exportedScene.entities.some(entity => entity.parent === propInstanceKey && rendersAsset(entity)),
            `standalone scene materializes the Prop member for ${asset.path}`);
        assert.ok(exportedCatalog.assets.some(entry => entry.id === asset.assetId && entry.path === asset.path));
        assert.equal(await hashFile(join(exportedAssets, asset.path)), asset.fingerprint);
    }
    await rename(fixture.project, `${fixture.project}-unavailable`);
    await rename(fixture.input, `${fixture.input}-unavailable`);
    await assert.rejects(stat(fixture.project), {code: 'ENOENT'});
    await assert.rejects(stat(fixture.input), {code: 'ENOENT'});

    const workingDirectory = join(playerRoot, 'independent-player');
    await mkdir(workingDirectory);
    const executable = join(installed, 'game.exe');
    assert.equal(await hashFile(executable), await hashFile(join(packageDirectory, 'release/player/game.exe')));
    const player = await execute(executable, ['--smoke-test'], {
        cwd: workingDirectory, timeout: 45_000, windowsHide: true, env: {
            ...process.env, APPDATA: join(playerRoot, 'appdata'), LOCALAPPDATA: join(playerRoot, 'local'),
            TEMP: join(playerRoot, 'temp'), TMP: join(playerRoot, 'temp'), ENGINE_LOG_DIR: join(playerRoot, 'logs'),
        },
    });
    assert.match(player.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
});

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`,
        'the GLB pack workspace');
}

async function choosePack(view, pid, root, paths, action = 'Import Static GLB Pack…') {
    await view.click('editor-asset-authoring button.import-trigger', {label: 'Import'});
    await view.click('#asset-import-options:popover-open button', {label: action});
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', picker, String(pid), join(packageDirectory, 'game-engine-editor.exe'), nativePickerTitle, root, ...paths,
    ], {timeout: 15_000, windowsHide: true});
    assert.deepEqual(JSON.parse(stdout), {pid, title: nativePickerTitle});
}

async function createDependentProp(view, fixture, keys) {
    const {revision} = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {request: {
        expected_revision: revision, command: {type: 'select', keys},
    }});
    await view.openAssets();
    await view.click('editor-prefab-authoring button', {label: 'Create Prop from Selection…'});
    await view.fill('dialog[open] input[placeholder="prop.json"]', dependentProp);
    await view.click('dialog[open] button', {label: 'Create Prop Asset'});
    await view.click('editor-prefab-source-editor dialog[open] button', {label: 'Close'});
    await view.waitFor('!document.querySelector("dialog[open]")', 'the saved dependent Prop source');
    const asset = (await readJson(fixture.catalog)).assets.find(entry => entry.path === dependentProp);
    assert.ok(asset?.id, 'the scene models are captured in a cataloged Prop source');

    await view.fill('editor-assets-panel input[aria-label="Search Assets"]', basename(dependentProp));
    await view.click('editor-assets-panel li[title=' + JSON.stringify(dependentProp) + '] > button');
    await view.click('editor-prefab-authoring button', {label: 'Place Linked Prop…'});
    await view.fill('dialog[open] input[aria-label="Placement position Z"]', '-3');
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await view.click('dialog[open] button', {label: 'Place Linked Instance'});
    await view.waitFor(snapshot + '.then(s => !document.querySelector("dialog[open]") && s.document.entities.some(entity => ' +
        'entity.linked_prefab?.source.source_id === ' + JSON.stringify(asset.id) + '))', 'the scene’s linked Prop instance');
    return asset;
}

function assertPrefabReferences(prefab, imported) {
    const meshes = prefab.entities.flatMap(entity => (entity.components ?? [])
        .filter(component => component.data.kind === 'mesh_renderer').map(component => component.data));
    for (const asset of imported) {
        assert.ok(meshes.some(mesh => mesh.asset_id === asset.assetId && mesh.mesh_id === asset.meshId), asset.path);
    }
}

async function reimportPack(view, pid, root, fixture, imported) {
    const originalCatalog = await readFile(fixture.catalog);
    const sources = await Promise.all(fixture.sources.map(path => readFile(path)));
    await writeFile(fixture.sources[1], 'Invalid GLB replacement');
    await choosePack(view, pid, root, fixture.sources, 'Reimport GLB Pack…');
    await view.click(`${dialog} button`, {label: 'Review Reimports'});
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
        .includes('Resolve the listed issues and review again.')`, 'the rejected replacement pack');
    const rejected = await readReviewRows(view);
    assert.equal(rejected.length, fixture.sources.length);
    assert.ok(rejected.find(row => row.source === 'lamp.glb')?.error);
    assert.equal(await view.evaluate(`Array.from(document.querySelectorAll(${JSON.stringify(`${dialog} button`)}))
        .some(button => button.textContent.trim() === 'Reimport Pack' && !button.matches(':disabled'))`), false);
    assert.deepEqual(await readFile(fixture.catalog), originalCatalog);
    for (const asset of imported) assert.equal(await hashFile(join(fixture.assets, asset.path)), asset.fingerprint);
    await view.click(`${dialog} button`, {label: 'Close Reimport GLB Pack'});
    await view.waitFor(`!document.querySelector(${JSON.stringify(dialog)})`, 'the rejected replacement dialog closed');

    await Promise.all(fixture.sources.map((path, index) => writeFile(path, changedGlb(sources[index]))));
    await choosePack(view, pid, root, fixture.sources, 'Reimport GLB Pack…');
    await view.click(`${dialog} button`, {label: 'Review Reimports'});
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
        .includes('The pack is ready to reimport.')`, 'the reviewed replacement pack');
    const reviewed = await readReviewRows(view);
    assert.deepEqual(reviewed.map(row => row.destination).sort(), imported.map(asset => asset.path).sort());
    assert.ok(reviewed.every(row => !row.error));
    const [successful, failing, ...skipped] = reviewed;
    const sourceIndex = fixture.sources.findIndex(path => basename(path) === failing.source);
    assert.ok(sourceIndex >= 0 && skipped.length >= 2);
    await writeFile(fixture.sources[sourceIndex], changedGlb(sources[sourceIndex], 'changed after approval'));
    await view.click(`${dialog} button`, {label: 'Reimport Pack'});
    await view.waitFor(`document.querySelector(${JSON.stringify(`${dialog} caption`)})?.textContent.trim()
        === 'GLB reimport results'`, 'the partial replacement results');
    const partial = await readReimportResults(view);
    assert.equal(partial.find(row => row.path === successful.destination)?.outcome, 'Reimported');
    assert.match(partial.find(row => row.path === failing.destination)?.outcome ?? '', /^Failed/);
    for (const file of skipped) assert.equal(partial.find(row => row.path === file.destination)?.outcome, 'Skipped');
    const afterPartial = await readJson(fixture.catalog);
    for (const asset of imported) {
        const entry = afterPartial.assets.find(entry => entry.id === asset.assetId);
        assert.equal(entry.revision, asset.path === successful.destination ? 2 : 1);
    }

    await writeFile(fixture.sources[sourceIndex], 'Invalid GLB replacement');
    await view.click(`${dialog} button`, {label: 'Review Failed and Skipped'});
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
        .includes('Resolve the listed issues and review again.')`, 'the rejected recovery review');
    const retryRejected = await readReviewRows(view);
    assert.deepEqual(retryRejected.map(row => row.destination), [failing, ...skipped].map(row => row.destination));
    assert.ok(retryRejected.find(row => row.source === failing.source)?.error);
    assert.deepEqual(await readJson(fixture.catalog), afterPartial);

    await writeFile(fixture.sources[sourceIndex], changedGlb(sources[sourceIndex]));
    await view.click(`${dialog} button`, {label: 'Review Failed and Skipped'});
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
        .includes('The pack is ready to reimport.')`, 'the corrected recovery review');
    const retry = await readReviewRows(view);
    assert.deepEqual(retry.map(row => row.destination), [failing, ...skipped].map(row => row.destination));
    assert.ok(retry.every(row => !row.error));
    await view.click(`${dialog} button`, {label: 'Reimport Remaining Files'});
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.innerText
        .includes("Reimported ${imported.length} of ${imported.length} GLB models.")`, 'the completed recovery');
    const results = await readReimportResults(view);
    assert.deepEqual(results.toSorted((a, b) => a.path.localeCompare(b.path)), imported.map(asset =>
        ({path: asset.path, outcome: 'Reimported'})).toSorted((a, b) => a.path.localeCompare(b.path)));
    const catalog = await readJson(fixture.catalog);
    for (const [index, asset] of imported.entries()) {
        const updated = catalog.assets.find(entry => entry.path === asset.path);
        assert.equal(updated.id, asset.assetId);
        assert.equal(updated.meshes[0].identity.id, asset.meshId);
        assert.equal(updated.revision, 2);
        const fingerprint = await hashFile(fixture.sources[index]);
        assert.notEqual(fingerprint, asset.fingerprint);
        assert.equal(await hashFile(join(fixture.assets, asset.path)), fingerprint);
        asset.fingerprint = fingerprint;
    }
    await view.click(`${dialog} button`, {label: 'Close Reimport GLB Pack'});
}

function readReimportResults(view) {
    return view.evaluate(`Array.from(document.querySelectorAll(${JSON.stringify(`${dialog} tbody tr`)}),
        row => ({path: row.cells[0].textContent.trim(), outcome: row.cells[1].textContent.trim()}))`);
}

function changedGlb(source, revision = 'batch reimport fixture') {
    const jsonLength = source.readUInt32LE(12);
    assert.equal(source.toString('ascii', 16, 20), 'JSON');
    const gltf = JSON.parse(source.toString('utf8', 20, 20 + jsonLength));
    gltf.asset.extras = {...gltf.asset.extras, revision};
    const json = Buffer.from(JSON.stringify(gltf));
    const chunkLength = Math.ceil(json.length / 4) * 4;
    const padding = Buffer.alloc(chunkLength - json.length, ' ');
    const header = Buffer.from(source.subarray(0, 20));
    const remainder = source.subarray(20 + jsonLength);
    header.writeUInt32LE(header.length + chunkLength + remainder.length, 8);
    header.writeUInt32LE(chunkLength, 12);
    return Buffer.concat([header, json, padding, remainder]);
}

async function reviewPack(view) {
    await fillPackField(view, 'Destination folder', destination);
    await fillPackField(view, 'Name prefix', prefix);
    await view.click(`${dialog} button`, {label: 'Review Pack'});
}

async function fillPackField(view, label, value) {
    const field = `Array.from(document.querySelectorAll(${JSON.stringify(`${dialog} input`)}))
        .find(input => [...input.labels].some(label => label.textContent.trim() === ${JSON.stringify(label)}))`;
    await view.waitFor(`!!(${field})`, label);
    await view.evaluate(`(${field}).dataset.testPackField = ${JSON.stringify(label)}`);
    await view.fill(`${dialog} input[data-test-pack-field=${JSON.stringify(label)}]`, value);
}

async function selectPreset(view, name) {
    const selector = JSON.stringify(`${dialog} select`);
    const value = JSON.stringify(name);
    await view.waitFor(`(() => {
        const select = document.querySelector(${selector});
        return select && !select.matches(':disabled') && [...select.options].some(item => item.value === ${value});
    })()`, 'the saved preset option');
    await view.evaluate(`(() => {
        const select = document.querySelector(${selector});
        select.focus();
        select.value = ${value};
        select.dispatchEvent(new Event('change', {bubbles: true}));
    })()`);
}

function readReviewRows(view) {
    return view.evaluate(`Array.from(document.querySelectorAll(${JSON.stringify(`${dialog} tbody tr`)}),
        row => ({source: row.cells[0].textContent.trim(), destination: row.cells[1].textContent.trim(),
            result: row.cells[2].textContent.trim(), error: row.cells[2].classList.contains('error')}))`);
}

function assertPlacements(document, assets) {
    for (const [index, asset] of assets.entries()) {
        const model = document.entities.find(entity => entity.key === asset.sceneKey &&
            entity.asset_id === asset.assetId && entity.mesh_id === asset.meshId);
        assert.ok(model, `the saved ${asset.path} model and mesh IDs reopened`);
        assert.ok(Math.abs(model.transform.position[0] - placementX(index)) < .001);
    }
}

async function writeFixture(root) {
    const project = join(root, 'project');
    const assets = join(project, 'assets');
    const input = join(root, 'external pack');
    const target = join(assets, destination);
    await Promise.all([target, join(assets, 'scenes'), join(assets, 'props'), input].map(path => mkdir(path, {recursive: true})));
    const sources = packModels.map(model => join(input, model.filename));
    const broken = join(input, 'broken.glb');
    const manifest = join(project, 'project.json');
    await Promise.all([
        ...packModels.map((model, index) => copyFile(
            new URL(`../editor-host/src-tauri/assets/primitives/${model.primitive}.glb`, import.meta.url), sources[index],
        )),
        writeFile(broken, 'Invalid GLB fixture'),
        writeFile(join(assets, relativeScene), JSON.stringify({schema_version: 8, entities: [], bindings: {}, lights: [],
            camera: {position: [0, 2, 7], yaw: 0, pitch: -.24, vertical_fov: .85, near: .1, far: 40},
            environment: {ambient_linear: [.8, .8, .8]}})),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: projectName, fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: 'main', scenes: [{id: 'main', asset_path: relativeScene}], behaviors: []})),
    ]);
    return {project, assets, manifest, catalog: join(assets, 'asset-catalog.json'), input, target, sources, broken};
}

async function hashFile(path) {
    return createHash('sha256').update(await readFile(path)).digest('hex');
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}

async function readOptional(path) {
    try {
        return await readFile(path);
    } catch (error) {
        if (error.code !== 'ENOENT') throw error;
        return null;
    }
}
