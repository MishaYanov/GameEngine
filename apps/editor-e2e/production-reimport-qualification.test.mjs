import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, mkdtemp, readFile, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const execute = promisify(execFile);
const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const blender = process.env.GAME_ENGINE_EDITOR_E2E_BLENDER;
const configured = process.platform === 'win32' && packageDirectory && outputRoot && blender;
const filePicker = fileURLToPath(new URL('./playtest-file-dialog.py', import.meta.url));
const locateTools = 'editor-asset-authoring';
const projectName = 'Workshop Prop Pack';
const scenePath = 'scenes/workshop.json';
const prefabPath = 'prefabs/spare-brace.json';
const props = ['crate', 'trestle'];
const modelPath = prop => `models/${prop}.glb`;
const hex = bytes => createHash('sha256').update(bytes).digest('hex');
const fileHash = async path => hex(await readFile(path));
const readJson = async path => JSON.parse(await readFile(path, 'utf8'));
const writeJson = (path, data) => writeFile(path, JSON.stringify(data, null, 2) + '\n');

test('Sequential Blender prop-pack reimports preserve authored objects and the last usable model', {
    skip: configured ? false : 'Set the packaged Windows Editor, isolated test output root, and Blender executable',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(blender));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'prop-pack-'));
    const source = join(evidence, 'source');
    const assets = join(source, 'assets');
    const manifest = join(source, 'project.json');
    const catalogPath = join(assets, 'asset-catalog.json');
    const sceneFile = join(assets, scenePath);
    const pack = join(evidence, 'blender-pack');
    const exportRoot = join(evidence, 'exports');
    await Promise.all([pack, exportRoot, join(assets, 'models'), join(assets, 'scenes'), join(assets, 'prefabs')]
        .map(path => mkdir(path, {recursive: true})));
    const blenderVersion = await exportPack(pack);
    const scene = {
        schema_version: 8, entities: [], bindings: {}, lights: [],
        camera: {position: [0, 2, 8], yaw: 0, pitch: -.12, vertical_fov: .85, near: .1, far: 50},
        environment: {ambient_linear: [.8, .8, .8]},
    };
    await Promise.all([...props.map(prop => copyFile(join(pack, `original-${prop}.glb`), join(assets, modelPath(prop)))),
        writeJson(sceneFile, scene), writeJson(manifest, {schema_version: 3, name: projectName, startup_scene_id: 'workshop',
            fixed_hz: 60, max_catchup_steps: 8, scenes: [{id: 'workshop', asset_path: scenePath}], behaviors: []})]);
    await withEditor('prop-pack-catalog', async ({view}) => {
        await openProject(view, manifest);
        const available = await view.invoke('editor_assets');
        for (const prop of props) assert.ok(catalogEntry(available, modelPath(prop)).asset_id);
    }, {openSample: false});

    const initialCatalog = (await readJson(catalogPath)).assets;
    const crate = catalogEntry(initialCatalog, modelPath('crate'));
    const trestle = catalogEntry(initialCatalog, modelPath('trestle'));
    const authored = [
        placement('crate-warehouse', crate, 'crate-frame', [-2, .65, 0], [.8, .1, .08, 1]),
        placement('crate-loading', crate, 'crate-frame', [1.5, .5, -.8], [.05, .55, .3, 1]),
        placement('trestle-repair', trestle, 'trestle-frame', [0, .6, -3], [.2, .3, .7, 1]),
    ];
    await writeJson(sceneFile, {...scene, entities: authored, bindings: {'loading-crate': 'crate-loading'}});
    // The doomed subasset is used only in a dependent Prop, outside the open Scene.
    await writeJson(join(assets, prefabPath), {schema_version: 3, entities: [
        placement('spare-brace', trestle, 'trestle-brace', [0, 0, 0], [.6, .45, .3, 1]),
    ]});
    let installed, expected, failedMessage;
    const versions = [];
    await withEditor('prop-pack-reimport', async ({view, pid}) => {
        await openProject(view, manifest);
        await view.resize(1580, 920);
        await view.click('[role="treeitem"][data-key="crate-loading"]');
        await view.fill('inspector-panel .name-field input', 'Loading Bay Crate');
        await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
        const before = await view.waitFor(`${invoke}('editor_snapshot').then(s => s.dirty && !s.transaction &&
            s.document.entities.some(entity => entity.key === 'crate-loading' && entity.name === 'Loading Bay Crate') && s)`,
        'committed loading bay crate name');
        expected = retainedPlacements(before.document, authored);
        assert.equal(expected.find(entity => entity.key === 'crate-loading').name, 'Loading Bay Crate');
        await view.openAssets();
        await view.click('editor-assets-panel button', {label: 'Entire project'});
        assert.ok(catalogEntry(await view.invoke('editor_assets'), prefabPath).asset_id);
        const dependent = catalogEntry((await readJson(catalogPath)).assets, prefabPath);
        assert.deepEqual(dependent.dependencies, [trestle.id]);

        for (const asset of [crate, trestle]) {
            const prop = props.find(prop => modelPath(prop) === asset.path);
            const replacement = join(pack, `revised-${prop}.glb`);
            await showModel(view, asset);
            await chooseReplacement(view, pid, evidence, replacement);
            await view.waitFor(`${invoke}('editor_assets').then(assets => assets.some(asset =>
                asset.asset_id === ${JSON.stringify(asset.id)} && asset.revision === ${asset.revision + 1}))`,
                `published revised ${prop}`);
            await view.waitFor(`document.querySelector('${locateTools}')?.textContent.includes('Asset reimported with its existing identity.') &&
                !document.querySelector('${locateTools}')?.querySelector('button[aria-label="Reimport GLB…"]')?.disabled`,
            `confirmed revised ${prop} in the Editor`);
            const after = catalogEntry((await readJson(catalogPath)).assets, asset.path);
            assert.equal(after.id, asset.id);
            assert.equal(after.revision, asset.revision + 1);
            assert.equal(after.fingerprint, await fileHash(replacement));
            assert.notEqual(after.fingerprint, asset.fingerprint);
            assert.deepEqual(meshIdentities(after), meshIdentities(asset));
            assert.notEqual(after.meshes.find(mesh => mesh.identity.source_key === `${prop}-frame`).identity.geometry_sha256,
                asset.meshes.find(mesh => mesh.identity.source_key === `${prop}-frame`).identity.geometry_sha256);
            assert.deepEqual(retainedPlacements((await view.invoke('editor_snapshot')).document, authored), expected);
            versions.push({before: asset.fingerprint, after: after.fingerprint, id: after.id, revision: after.revision,
                meshes: meshIdentities(after), path: asset.path, operation: prop});
        }

        const lastCatalog = await readFile(catalogPath);
        const lastUsable = await readFile(join(assets, modelPath('trestle')));
        const beforeFailure = await view.invoke('editor_snapshot');
        await showModel(view, trestle);
        await chooseReplacement(view, pid, evidence, join(pack, 'missing-trestle-brace.glb'));
        failedMessage = await view.waitFor(`document.querySelector('${locateTools}')?.textContent.match(/Reimport would remove or ambiguously replace referenced mesh identity [^\s]+/)?.[0]`,
            'the native rejection for the missing stable Prop dependency');
        assert.ok(failedMessage.endsWith(meshIdentities(trestle)['trestle-brace']));
        assert.deepEqual(await readFile(catalogPath), lastCatalog);
        assert.deepEqual(await readFile(join(assets, modelPath('trestle'))), lastUsable);
        assert.equal((await view.invoke('editor_snapshot')).revision, beforeFailure.revision);
        assert.deepEqual(catalogEntry((await readJson(catalogPath)).assets, prefabPath), dependent);
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(`${invoke}('editor_snapshot').then(s => !s.dirty)`, 'the saved scene');
    }, {openSample: false});

    await withEditor('prop-pack-reopen', async ({view}) => {
        await openProject(view, manifest);
        assert.deepEqual(retainedPlacements((await view.invoke('editor_snapshot')).document, authored), expected);
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`${invoke}('editor_viewport_editor_state').then(s => s.settings.view === 'game')`, 'native Editor Play view');
        await view.waitFor(`${invoke}('editor_viewport_status').then(s => s.visible && !s.error && s.instances >= 3)`,
            'three prop placements render after reimport');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${invoke}('editor_snapshot').then(s => s.mode === 'edit' && s)`, 'Editor Play stopped');
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination: exportRoot});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false});
    for (const asset of versions) assert.equal(await fileHash(join(installed.path, 'assets', asset.path)), asset.after);
    const exportedCatalog = (await readJson(join(installed.path, 'assets', 'asset-catalog.json'))).assets;
    assert.deepEqual(catalogEntry(exportedCatalog, prefabPath).dependencies, [trestle.id]);
    const exportedProp = await readJson(join(installed.path, 'assets', prefabPath));
    assert.equal(exportedProp.entities[0].components.find(component => component.data.kind === 'mesh_renderer').data.mesh_id,
        meshIdentities(trestle)['trestle-brace']);
    const exported = join(installed.path, 'game.exe');
    const playerHash = await fileHash(exported);
    assert.equal(playerHash, await fileHash(join(packageDirectory, 'release/player/game.exe')));
    const sourcePath = await realpath(source);
    assert.equal(relative(evidence, sourcePath), 'source');
    await rename(sourcePath, join(evidence, 'source-unavailable'));
    const player = await smokePlayer(exported, evidence);
    const report = {blenderVersion, build: {editor: await fileHash(join(packageDirectory, 'game-engine-editor.exe')), player: playerHash},
        editorPlay: 'three rendered placements after reopen', assets: versions, authored: expected,
        rejectedReplacement: failedMessage, independentPlayer: player.trim(), exportPath: installed.path};
    await writeJson(join(evidence, 'prop-pack-report.json'), report);
    console.log('Prop-pack reimport qualification evidence: ' + evidence);
});

const invoke = 'window.__TAURI_INTERNALS__.invoke';

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`,
        'the prop-pack workspace');
}

function meshIdentities(asset) {
    return Object.fromEntries(asset.meshes.map(mesh => [mesh.identity.source_key, mesh.identity.id]));
}

function catalogEntry(assets, path) {
    const result = assets.find(asset => asset.path === path);
    assert.ok(result, 'Catalog contains ' + path);
    return result;
}

function placement(key, asset, mesh, position, color) {
    const geometry = asset.meshes.find(value => value.identity.source_key === mesh);
    assert.ok(geometry, 'Stable Blender subasset ' + mesh);
    return {key, name: key, transform: {position, rotation: [0, .18, 0], scale: [1, 1, 1]}, components: [
        {id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer', model_path: asset.path,
            asset_id: asset.id, mesh_id: geometry.identity.id, mesh_index: geometry.index,
            material: {base_color_factor: color, pbr: {metallic: 0, roughness: .72}}}},
        {id: 'collider', schema_version: 1, enabled: true, data: {kind: 'collider', collider: {kind: 'box',
            half_extents: [.45, .55, .4], offset: [0, 0, 0]}}},
    ]};
}

function retainedPlacements(document, authored) {
    assert.equal(document.bindings['loading-crate'], 'crate-loading');
    return authored.map(expected => {
        const entity = document.entities.find(candidate => candidate.key === expected.key);
        assert.ok(entity, `Retained placement ${expected.key}`);
        const [mesh, collider] = expected.components.map(component => component.data);
        assert.equal(entity.asset_id, mesh.asset_id);
        assert.equal(entity.mesh_id, mesh.mesh_id);
        assert.deepEqual(entity.transform, expected.transform);
        assert.deepEqual(entity.material, mesh.material);
        assert.deepEqual(entity.collider, collider.collider);
        return entity;
    });
}

async function showModel(view, asset) {
    await view.fill('input[aria-label="Search Assets"]', asset.path.split('/').at(-1));
    await view.click(`.asset-grid button[data-asset-id=${JSON.stringify(asset.id)}]`);
}

async function chooseReplacement(view, pid, root, file) {
    await view.click(`${locateTools} button`, {label: 'Reimport GLB…'});
    const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', filePicker, String(pid), image, 'Import binary glTF model', root, file], {timeout: 12_000, windowsHide: true});
    assert.deepEqual(JSON.parse(stdout), {pid, title: 'Import binary glTF model'});
}

async function smokePlayer(executable, evidence) {
    const cwd = join(evidence, 'independent-player');
    const environment = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(variable => [variable, join(cwd, variable.toLowerCase())]));
    await Promise.all(Object.values(environment).map(path => mkdir(path, {recursive: true})));
    const {stdout} = await execute(executable, ['--smoke-test'], {cwd, env: {...process.env, ...environment},
        timeout: 90_000, windowsHide: true});
    assert.match(stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    await writeFile(join(evidence, 'player-smoke.log'), stdout);
    return stdout;
}

async function exportPack(pack) {
    const exporter = fileURLToPath(new URL('../../integrations/blender/', import.meta.url));
    const script = join(pack, 'produce_pack.py');
    await writeFile(script, blenderScript);
    const {stdout, stderr} = await execute(blender, ['--background', '--factory-startup', '--python-exit-code', '1',
        '--python', script, '--', exporter, pack], {cwd: pack, timeout: 60_000, windowsHide: true});
    await writeFile(join(pack, 'blender.log'), stdout + stderr);
    assert.match(stdout, /Prop pack exported/);
    return stdout.split(/\r?\n/).find(line => line.startsWith('Blender '));
}

const blenderScript = String.raw`
from pathlib import Path
import sys
import bpy

exporter, output = sys.argv[sys.argv.index('--') + 1:]
sys.path.insert(0, exporter)
from game_engine_export import register, unregister
from game_engine_export.static_glb import MESH_ID, read_glb

directory = Path(output)
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.context.scene.unit_settings.system = 'METRIC'
props = {}
for prop, spans in {'crate': ((1.1, .75, .85), (.1, .78, .12)),
                    'trestle': ((1.35, .42, 1.0), (.82, .12, .15))}.items():
    group = []
    for part, dims in zip(('frame', 'brace'), spans, strict=True):
        bpy.ops.mesh.primitive_cube_add(size=1)
        obj = bpy.context.object
        obj.name = f'{prop}-{part}'
        obj.data.name = obj.name
        obj.data[MESH_ID] = obj.name
        for vertex in obj.data.vertices:
            vertex.co = tuple(axis * dimension for axis, dimension in zip(vertex.co, dims, strict=True))
        group.append(obj)
    props[prop] = group

def save_asset(name, objects):
    bpy.ops.object.select_all(action='DESELECT')
    for obj in objects:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objects[0]
    path = directory / name
    assert bpy.ops.export_scene.game_engine_glb(filepath=str(path)) == {'FINISHED'}
    model, _ = read_glb(path)
    assert {mesh['extras'][MESH_ID] for mesh in model['meshes']} == {obj.data[MESH_ID] for obj in objects}

register()
try:
    for prop, objects in props.items():
        save_asset(f'original-{prop}.glb', objects)
    for prop, objects in props.items():
        frame = objects[0]
        for vertex in frame.data.vertices:
            vertex.co.x *= 1.25
        frame.data.update()
        frame.data.name += '-revised'
        save_asset(f'revised-{prop}.glb', objects)
    save_asset('missing-trestle-brace.glb', props['trestle'][:1])
    bpy.ops.wm.save_as_mainfile(filepath=str(directory / 'workshop-prop-pack.blend'), check_existing=False)
    print('Prop pack exported')
finally:
    unregister()
`;
