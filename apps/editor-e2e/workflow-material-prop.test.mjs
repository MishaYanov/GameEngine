import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {readFile} from 'node:fs/promises';
import {dirname, join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const desktop = process.platform === 'win32' && !!packageDirectory;
const options = {skip: !desktop, timeout: 110_000};
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const snapshot = invoke + '("editor_snapshot")';
const viewport = invoke + '("editor_viewport_editor_state")';
const status = invoke + '("editor_viewport_status")';
const material = 'editor-material-graph';
const modal = 'dialog[open]';
const graph = material + ' ' + modal;
const prefab = 'editor-prefab-authoring';
const sourcePath = 'qualification-cube.json';
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);

async function native(pid, action, ...coordinates) {
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action,
        ...coordinates.map(String),
    ], {timeout: 5000, windowsHide: true});
    return JSON.parse(stdout);
}

async function createProject(view, root, name) {
    await view.resize(1540, 900);
    await view.fill('#project-name', name);
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type=submit]');
    await view.waitFor(status + '.then(state => state.visible && !state.error && state.draw_calls > 0)',
        'the stock Scene viewport');
    return join(root, name, 'project.json');
}

async function reopenProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.resize(1540, 900);
    await view.waitFor(status + '.then(state => state.visible && !state.error && state.draw_calls > 0)',
        'the reopened stock Scene viewport');
}

async function createCube(view) {
    await view.click('scene-entities-panel button[aria-label="Create Object"]');
    await view.click('[role="menuitem"]', {label: 'Cube'});
    return view.waitFor(snapshot +
        '.then(state => state.document.entities.find(item => item.key === state.selection[0] && item.name === "Cube")?.key)',
        'the newly selected Cube');
}

async function diskScene(manifestPath) {
    const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
    const scene = manifest.scenes.find(item => item.id === manifest.startup_scene_id);
    return JSON.parse(await readFile(join(dirname(manifestPath), 'assets', scene.asset_path), 'utf8'));
}

function savedMaterial(scene, key) {
    const object = scene.entities.find(item => item.key === key);
    return object.components.find(component => component.data.kind === 'mesh_renderer').data.material;
}

function placementIdentity(entity) {
    const {source, entity_map, bindings, overrides} = entity.linked_prefab;
    return {
        key: entity.key,
        sourceId: source.source_id,
        sourcePath: source.path,
        fingerprint: source.fingerprint,
        entityMap: entity_map,
        bindings,
        overrides,
        position: entity.transform.position.map(value => value === 0 ? 0 : value),
    };
}

test('Material Graph reports a missing connection and persists the compiled Base Color', options, async () => {
    let project, cubeKey, preview;
    await withEditor('material-workflow', async ({view, root}) => {
        project = await createProject(view, root, 'Material Qualification');
        cubeKey = await createCube(view);
        await view.click('workspace-toolbar button', {label: 'Save Scene'});
        await view.waitFor(snapshot + '.then(state => !state.dirty)', 'the baseline cube saved');
        await view.click(material + ' > button', {label: 'Create Material Graph'});
        const swatch = `document.querySelector('${graph} [aria-label="Base color preview"] output')?.textContent.trim()`;
        const baseline = await view.waitFor(swatch, 'the initial Base Color');

        // Wire hit targets are SVG strokes, so put keyboard focus on the
        // accessible target before testing the user-facing Delete shortcut.
        await view.waitFor(`(() => {
            const wire = document.querySelector('${graph} .wire-hit');
            if (!wire) return false;
            wire.focus();
            return document.activeElement === wire;
        })()`, 'keyboard focus on the Base Color connection');
        await view.key('Delete', {code: 'Delete', windowsVirtualKeyCode: 46});
        await view.waitFor(`document.querySelector('${graph} .graph-workspace > [role="alert"]')
            ?.textContent.includes('Connect a color')`, 'the native compiler identifies the missing connection');
        await view.click(graph + ' button', {label: 'Save Scene'});
        await view.waitFor(`document.querySelector('${graph} .graph-workspace > [role="alert"]')
            ?.textContent.includes('Connect a color')`, 'the invalid graph remains editable after rejecting save');
        assert.equal(savedMaterial(await diskScene(project), cubeKey)?.source_graph, undefined);

        await view.click(graph + ' button', {label: 'Fit graph'});
        await view.click(graph + ' button', {label: 'color Color output, vector3'});
        await view.click(graph + ' button', {label: 'material Base color input, vector3'});
        await view.fill(graph + ' [aria-label="Color Red"]', '0.24');
        preview = await view.waitFor(`(() => {
            const swatch = ${swatch};
            return swatch && swatch !== ${JSON.stringify(baseline)} && swatch;
        })()`, 'the new Base Color compiled before save');
        assert.equal(savedMaterial(await diskScene(project), cubeKey)?.source_graph, undefined);
        await view.click(graph + ' button', {label: 'Save Scene'});
        await view.waitFor(snapshot + '.then(state => !state.dirty && state.document.entities.some(item => item.key === ' +
            JSON.stringify(cubeKey) + ' && item.material?.source_graph?.domain === "shader"))', 'the compiled Material Graph saved');
        const saved = savedMaterial(await diskScene(project), cubeKey);
        assert.equal(saved.source_graph.domain, 'shader');
        assert.ok(Math.abs(saved.base_color_factor[0] - .24) < .0001);
    }, {openSample: false});

    await withEditor('material-workflow-reopen', async ({view}) => {
        await reopenProject(view, project);
        await view.click('scene-entities-panel [role="treeitem"][data-key=' + JSON.stringify(cubeKey) + ']');
        await view.click(material + ' > button', {label: 'Edit Material Graph'});
        assert.equal(await view.waitFor(`document.querySelector('${graph} [aria-label="Base color preview"] output')
            ?.textContent.trim()`, 'the saved Base Color on reopen'), preview);
    }, {openSample: false});
});

test('Linked Prop placement snaps, cancels, and keeps source identity across Undo, Redo, and reopen', options, async () => {
    let project, placed;
    const linked = snapshot + '.then(state => state.document.entities.filter(item => item.linked_prefab))';
    await withEditor('prop-placement-workflow', async ({view, pid, root}) => {
        project = await createProject(view, root, 'Prop Qualification');
        await createCube(view);
        const initialViewport = await view.invoke('editor_viewport_editor_state');
        if (!initialViewport.settings.snap) await view.click('button[aria-label="Snap"]');
        const step = await view.waitFor(viewport + '.then(state => state.settings.snap && state.settings.move_snap)',
            'the native viewport snap increment');

        await view.openAssets();
        await view.click(prefab + ' button', {label: 'Create Prop from Selection…'});
        await view.fill(modal + ' input[placeholder="prop.json"]', sourcePath);
        await view.click(modal + ' button', {label: 'Create Prop Asset'});
        await view.click('editor-prefab-source-editor ' + modal + ' button', {label: 'Close'});
        await view.waitFor('!document.querySelector("dialog[open]")', 'the completed Prop source review');
        const catalog = JSON.parse(await readFile(join(dirname(project), 'assets', 'asset-catalog.json'), 'utf8'));
        const source = catalog.assets.find(asset => asset.path === sourcePath);
        assert.ok(source?.id, 'the created Prop source has a catalog ID');

        const beginPlacement = async () => {
            await view.openAssets();
            await view.click('editor-assets-panel li[title=' + JSON.stringify(sourcePath) + '] > button');
            await view.click(prefab + ' button', {label: 'Place Linked Prop…'});
            await view.click(modal + ' button', {label: 'Place in Scene'});
            await view.waitFor(viewport + '.then(state => state.placement?.path === ' + JSON.stringify(sourcePath) + ')',
                'the native linked Prop placement gesture');
            const {width, height} = await native(pid, 'info');
            return [Math.round(width * .55), Math.round(height * .5)];
        };
        const undo = () => view.click('workspace-toolbar button', {label: 'Undo'});
        const redo = () => view.click('workspace-toolbar button', {label: 'Redo'});
        const firstPoint = await beginPlacement();
        await native(pid, 'right-click', ...firstPoint);
        await view.waitFor(viewport + '.then(state => state.placement === null)', 'right-click cancels placement');
        assert.deepEqual(await view.evaluate(linked), []);

        const point = await beginPlacement();
        await native(pid, 'left-release', ...point);
        assert.equal((await view.invoke('editor_viewport_editor_state')).placement?.path, sourcePath,
            'releasing without a matching press leaves placement active');
        assert.deepEqual(await view.evaluate(linked), []);
        await native(pid, 'click', ...point);
        placed = await view.waitFor(linked + '.then(items => items.length === 1 && items[0])', 'one linked Prop appears');
        assert.equal(placed.linked_prefab.source.source_id, source.id);
        const onGrid = placed.transform.position.filter(value => Math.abs(value / step - Math.round(value / step)) < .0001);
        assert.ok(onGrid.length >= 2, 'two in-plane axes use the active snap increment');

        await undo();
        await view.waitFor(linked + '.then(items => items.length === 0)', 'Undo removes the linked instance');
        await redo();
        const redone = await view.waitFor(linked + '.then(items => items.length === 1 && items[0])', 'Redo restores the linked instance');
        assert.deepEqual(placementIdentity(redone), placementIdentity(placed));
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(state => !state.dirty)', 'the linked instance saved to disk');
        const saved = (await diskScene(project)).entities.find(item => item.key === placed.key);
        assert.deepEqual(placementIdentity(saved), placementIdentity(placed));
    }, {openSample: false});

    await withEditor('prop-placement-reopen', async ({view}) => {
        await reopenProject(view, project);
        const reopened = await view.waitFor(linked + '.then(items => items.length === 1 && items[0])', 'the linked instance after reopen');
        assert.deepEqual(placementIdentity(reopened), placementIdentity(placed));
    }, {openSample: false});
});
