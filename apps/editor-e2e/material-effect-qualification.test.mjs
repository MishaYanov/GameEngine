import assert from 'node:assert/strict';
import {mkdir, mkdtemp, readFile, realpath, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {setTimeout as delay} from 'node:timers/promises';
import {packageDirectory, withEditor} from './desktop.mjs';
import {bindDefinitions} from './reflection-fixture.mjs';
import {writeRuntimeMaterialFixture} from './runtime-material-fixture.mjs';

const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const available = process.platform === 'win32' && packageDirectory && root;
const editor = 'editor-material-effect-editor';
const compiled = 'document.querySelector("' + editor + '")?.innerText.includes("Effect compiled.")';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';

async function authorEffect(view) {
    await view.click(editor + ' button', {label: 'UV blend'});
    await view.waitFor(compiled, 'effect preview');
    const pixels = 'document.querySelector("' + editor + ' canvas").toDataURL()';
    const good = await view.evaluate(pixels);
    await view.fill(editor + ' textarea', JSON.stringify({
        version: 1, expressions: [{op: 'invert', input: 0}], base_color: 0,
    }));
    await view.waitFor('document.body.innerText.includes("Showing the last successful preview.") && ' +
        '!!document.querySelector("editor-material-effect-editor .error") && ' +
        '[...document.querySelectorAll("dialog button")].some(b => b.innerText.trim() === "Save material" && b.disabled)',
        'invalid draft preserves the preview and blocks publication');
    assert.equal(await view.evaluate(pixels), good);
    await view.click(editor + ' button', {label: 'Invert base'});
    await view.waitFor(compiled, 'recovered preview');
    assert.notEqual(await view.evaluate(pixels), good);
}

async function authorMaterial(view, manifest, build) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Runtime Materials")', 'materials workspace');
    await view.resize(1500, 940);
    await view.click('scene-entities-panel [role="treeitem"][data-key="target"]');
    await view.waitFor(snapshot + '.then(s => s.selection[0] === "target")', 'select target');
    // On a cold launch, the Inspector can still be laying out the new selection.
    await view.waitFor('document.querySelector("inspector-panel")?.innerText.includes("Mesh Renderer")',
        'selected mesh inspector');
    await view.evaluate('document.fonts.ready.then(() => true)');
    await delay(300);
    await view.click('inspector-panel button', {label: 'Edit Mesh Renderer'});
    await view.click('editor-material-binding-fields button', {label: 'New material'});
    await view.waitFor('!!document.querySelector("dialog[open] input[name=materialPath]")', 'definition dialog');
    await delay(450);
    await view.fill('dialog input[name="materialPath"]', 'custom.material.json');
    await view.click(editor + ' summary');
    await build(view);
    await view.click('dialog button', {label: 'Save material'});
    await view.waitFor('!document.querySelector("dialog[open] input[name=materialPath]")', 'catalog publication');
    await view.click('inspector-panel button', {label: 'Apply Component'});
    await view.waitFor(snapshot + '.then(s => s.dirty)', 'scene binding');
    await view.click('workspace-toolbar button', {label: 'Save All'});
    await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty)', 'saved binding');
}

test('Material effect preview recovers from invalid wiring before publication', {
    skip: available ? false : 'Set a standard package and verification directory', timeout: 90_000,
}, async () => {
    await mkdir(root, {recursive: true});
    const source = await mkdtemp(join(await realpath(root), 'effect-authoring-'));
    const manifest = await writeRuntimeMaterialFixture(source);
    await withEditor('effect-author', ({view}) => authorMaterial(view, manifest, authorEffect), {openSample: false});
    const asset = JSON.parse(await readFile(join(source, 'assets/custom.material.json'), 'utf8'));
    assert.equal(asset.effect.expressions[asset.effect.base_color].op, 'invert');
});

test('Shader graph authoring compiles, persists a subgraph and reopens', {
    skip: available ? false : 'Set a standard package and verification directory', timeout: 90_000,
}, async () => {
    await mkdir(root, {recursive: true});
    const source = await mkdtemp(join(await realpath(root), 'graph-authoring-'));
    const manifest = await writeRuntimeMaterialFixture(source);
    const graph = 'editor-shader-graph-editor';
    await withEditor('graph-author', ({view}) => authorMaterial(view, manifest, async view => {
        await view.click(editor + ' button', {label: 'New shader graph'});
        await view.waitFor(compiled, 'compiled graph');
        await view.waitFor('!!document.querySelector("' + graph + ' editor-graph")', 'shader canvas');
        await view.click(graph + ' button', {label: 'Add subgraph'});
        await view.waitFor(compiled, 'compiled subgraph');
        await view.click(graph + ' button', {label: 'Undo graph edit'});
        await view.click(graph + ' button', {label: 'Redo graph edit'});
        await view.waitFor(compiled, 'compiled restored graph');
    }), {openSample: false});
    const asset = JSON.parse(await readFile(join(source, 'assets/custom.material.json'), 'utf8'));
    assert.equal(asset.shader_graph.version, 2);
    assert.equal(asset.shader_graph.subgraphs.length, 1);
    assert.equal(asset.effect, undefined);
    await withEditor('graph-read', async ({view}) => {
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        const state = await view.invoke('editor_authoring_scope');
        const request = {expectedGeneration: state.workspace_generation, expectedRevision: state.revision};
        const materials = await view.invoke('editor_list_materials', request);
        const loaded = await view.invoke('editor_load_material', {...request, assetId: materials[0].id});
        assert.deepEqual(loaded.definition.shader_graph, asset.shader_graph);
        const preview = await view.invoke('editor_preview_material_effect', {source: JSON.stringify(loaded.definition), seconds: 0});
        assert.equal(preview.rgb.length, 48 * 48 * 3);
    }, {openSample: false});
});

test('A ninth bound effect variant leaves the saved material, catalog and preview intact', {
    skip: available ? false : 'Set a standard package and verification directory', timeout: 90_000,
}, async () => {
    await mkdir(root, {recursive: true});
    const source = await mkdtemp(join(await realpath(root), 'effect-limit-'));
    const manifest = await writeRuntimeMaterialFixture(source);
    const assetRoot = join(source, 'assets');
    const scene = JSON.parse(await readFile(join(assetRoot, 'scenes/materials.json'), 'utf8'));
    const original = {version: 1, expressions: [{op: 'base'}], base_color: 0};
    const parameters = {gain: {type: 'float', value: .5}};
    await bindDefinitions(source, scene, {target: {parameters, effect: original}});
    const target = scene.entities.find(e => e.key === 'target');
    for (let i = 1; i < 9; i++) {
        const copy = structuredClone(target);
        copy.key = copy.name = 'plate' + i;
        copy.components[0].data.material.binding.overrides = {gain: {type: 'float', value: i}};
        scene.entities.push(copy);
    }
    await writeFile(join(assetRoot, 'scenes/materials.json'), JSON.stringify(scene));
    const catalog = join(assetRoot, 'asset-catalog.json');
    const asset = join(assetRoot, 'materials/target.material.json');
    const before = await Promise.all([catalog, asset].map(path => readFile(path)));
    await withEditor('effect-limit', async ({view}) => {
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        const scope = await view.invoke('editor_authoring_scope');
        const request = {expectedGeneration: scope.workspace_generation, expectedRevision: scope.revision};
        const [item] = await view.invoke('editor_list_materials', request);
        const read = () => view.invoke('editor_load_material', {...request, assetId: item.id});
        const preview = definition => view.invoke('editor_preview_material_effect', {source: JSON.stringify(definition), seconds: 0});
        const saved = await read();
        const initial = await preview(saved.definition);
        const effect = {version: 1, expressions: [
            {op: 'base'}, {op: 'parameter', name: 'gain'}, {op: 'multiply', a: 0, b: 1},
        ], base_color: 2};
        const args = {...request, assetId: item.id, expectedFingerprint: item.fingerprint, path: null,
            definition: {...saved.definition, effect}};
        // Catch the native rejection in the WebView before CDP discards its string payload.
        const error = await view.evaluate('window.__TAURI_INTERNALS__.invoke("editor_save_material", ' +
            JSON.stringify(args) + ').then(() => null, String)');
        assert.match(error, /eight distinct bound material effects/);
        assert.deepEqual(await preview((await read()).definition), initial);
    }, {openSample: false});
    assert.deepEqual(await Promise.all([catalog, asset].map(path => readFile(path))), before);
});
