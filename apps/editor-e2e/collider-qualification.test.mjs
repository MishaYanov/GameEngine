import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, realpath, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';

const exec = promisify(execFile);
const pointerPath = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const name = 'Collider Qualification';
const sceneId = 'court';
const scenePath = `scenes/${sceneId}.json`;
const tools = 'editor-playtest-tools';
const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const sceneComponents = 'inspector-panel editor-scene-component-inspector editor-component-editor';
const editCollider = `${sceneComponents} button[aria-label="Edit Collider"]`;
const colliderEditor = `${sceneComponents} editor-collider-inspector`;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const zero = [0, 0, 0];
const one = [1, 1, 1];

test('Inspector-authored arch and rotated wall survive save, reopening, and exported Player replay', {
    skip: process.platform === 'win32' && packageDirectory && evidenceRoot
        ? false : 'Set the packaged Windows Editor and isolated output root',
    timeout: 220_000,
}, async () => {
    const editor = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const build = {
        editor_sha256: await sha256(editor),
        player_sha256: await sha256(join(packageDirectory, 'release/player/game.exe')),
    };
    let evidence, manifest, savedScene;
    await withEditor('collision-author', async ({view, root}) => {
        evidence = root;
        manifest = await writeColliderFixture(join(root, 'source'));
        await open(view, manifest);

        await openCollider(view, 'arch');
        await chooseShape(view, 'compound');
        await changeNumber(view, 'Part offset X', -1.25);
        await changeNumber(view, 'Part offset Y', 1.3);
        await addBox(view, 2);
        await changeNumber(view, 'Part offset X', 1.25);
        await changeNumber(view, 'Part offset Y', 1.3);
        await changeNumber(view, 'Part half extents X', .3);
        await changeNumber(view, 'Part half extents Y', 1.3);
        await changeNumber(view, 'Part half extents Z', .22);
        await addBox(view, 3);
        await changeNumber(view, 'Part offset Y', 2.75);
        await changeNumber(view, 'Part half extents X', 1.55);
        await changeNumber(view, 'Part half extents Y', .2);
        await changeNumber(view, 'Part half extents Z', .28);
        await changeNumber(view, 'Part rotation X (°)', 10);
        await applyCollider(view, 'arch', 'compound');

        await openCollider(view, 'wall');
        await chooseShape(view, 'oriented_box');
        await applyCollider(view, 'wall', 'oriented_box');

        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.transaction)', 'both authored colliders saved');
        savedScene = await readJson(join(root, 'source', 'assets', scenePath));
        assertSavedColliders(savedScene);
    }, {openSample: false});

    const tracePath = join(evidence, 'editor-route.json');
    let installation, editorSummary, samples, collisionShapes;
    await withEditor('collision-reopen', async ({view, pid}) => {
        await open(view, manifest);
        const scene = await view.invoke('editor_snapshot');
        assert.equal(scene.dirty, false);
        assert.deepEqual(sceneCollider(scene.document, 'arch'), sceneCollider(savedScene, 'arch'));
        assert.deepEqual(sceneCollider(scene.document, 'wall'), sceneCollider(savedScene, 'wall'));
        await openCollider(view, 'arch');
        assert.equal(await view.evaluate(`document.querySelector('${colliderEditor} select').value`), 'compound');
        await view.click(`${sceneComponents} button`, {label: 'Discard Component Draft'});
        await view.waitFor(`!document.querySelector('${colliderEditor}')`, 'the reopened collider draft closed');

        const {shapes} = await view.invoke('editor_collisions');
        const arch = shapes.find(shape => shape.entity === 'arch');
        const wall = shapes.find(shape => shape.entity === 'wall');
        assert.equal(arch.kind, 'compound');
        assert.equal(arch.parts.length, 3);
        assert.ok(arch.parts[0].max[0] < -.9 && arch.parts[1].min[0] > .9);
        assert.ok(arch.parts[2].min[1] > 2.49);
        assert.equal(wall.kind, 'oriented_box');
        const edge = wall.corners[1].map((axis, index) => axis - wall.corners[0][index]);
        assert.ok(Math.abs(edge[0]) > 2 && Math.abs(edge[0] - edge[1]) < 1e-5);
        collisionShapes = {arch, wall};

        editorSummary = await recordRoute(view, pid, editor, tracePath);
        const trace = await readJson(tracePath);
        samples = trace.records.filter(record => record.type === 'position' && record.actor === 'walker');
        assertRoute(trace, samples);
        assert.deepEqual(editorSummary.checkpoints.map(point => point.name), ['arch-crossed']);

        const authoring = await view.invoke('editor_snapshot');
        assert.deepEqual(sceneCollider(authoring.document, 'arch'), sceneCollider(savedScene, 'arch'));
        assert.deepEqual(sceneCollider(authoring.document, 'wall'), sceneCollider(savedScene, 'wall'));
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const prepared = await view.invoke('editor_prepare_project_build', {expectedRevision: authoring.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: prepared.build_id});
        const staged = await readJson(join(installation.path, 'assets', scenePath));
        assert.deepEqual(sceneCollider(staged, 'arch'), sceneCollider(savedScene, 'arch'));
        assert.deepEqual(sceneCollider(staged, 'wall'), sceneCollider(savedScene, 'wall'));
    }, {openSample: false});

    await rename(join(evidence, 'source'), join(evidence, 'source-unavailable'));
    const {summary: playerSummary} = await installedPlaytest(installation.path, tracePath, evidence, {timeout: 140_000});
    assert.deepEqual(playerSummary, editorSummary, 'Player reproduces the Editor checkpoint and fixed-step samples');
    await writeFile(join(evidence, 'collider-qualification-report.json'), JSON.stringify({
        build, collisionShapes, editorSummary, playerSummary, samples, exportPath: installation.path,
    }, null, 2) + '\n');
    console.log(`Collider qualification evidence: ${evidence}`);
});

test('Baked mesh arch and convex wall agree in Editor Play and an exported Player', {
    skip: process.platform === 'win32' && packageDirectory && evidenceRoot
        ? false : 'Set the packaged Windows Editor and isolated output root',
    timeout: 220_000,
}, async () => {
    const editor = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const build = {
        editor_sha256: await sha256(editor),
        player_sha256: await sha256(join(packageDirectory, 'release/player/game.exe')),
    };
    let evidence, manifest, saved;
    await withEditor('mesh-collision-author', async ({view, root}) => {
        evidence = root;
        manifest = await writeColliderFixture(join(root, 'source'), false, true);
        await open(view, manifest);
        for (const [key, kind, label] of [
            ['arch', 'static_tri_mesh', 'Bake Static Triangle Mesh'], ['wall', 'convex_hull', 'Bake Convex Hull'],
        ]) {
            await openCollider(view, key);
            await view.click(`${colliderEditor} button`, {label});
            await view.waitFor(`document.querySelector('${colliderEditor} select')?.value === '${kind}'`, `${kind} preview`);
            await applyCollider(view, key, kind);
        }
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.transaction)', 'both baked colliders saved');
        saved = await readJson(join(root, 'source', 'assets', scenePath));
        assert.equal(sceneCollider(saved, 'arch').indices.length / 3, 36);
        assert.equal(sceneCollider(saved, 'wall').vertices.length, 8);
    }, {openSample: false});

    const tracePath = join(evidence, 'editor-route.json');
    let installation, editorSummary;
    await withEditor('mesh-collision-reopen', async ({view, pid}) => {
        await open(view, manifest);
        const document = (await view.invoke('editor_snapshot')).document;
        for (const key of ['arch', 'wall']) assert.deepEqual(sceneCollider(document, key), sceneCollider(saved, key));
        const {shapes} = await view.invoke('editor_collisions');
        for (const [key, kind] of [['arch', 'static_tri_mesh'], ['wall', 'convex_hull']]) {
            const shape = shapes.find(item => item.entity === key);
            assert.equal(shape.kind, kind);
            assert.ok(shape.edges.length > 8);
        }
        editorSummary = await recordRoute(view, pid, editor, tracePath);
        const trace = await readJson(tracePath);
        assertRoute(trace, trace.records.filter(record => record.type === 'position' && record.actor === 'walker'));
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const {revision: expectedRevision} = await view.invoke('editor_snapshot');
        const prepared = await view.invoke('editor_prepare_project_build', {expectedRevision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: prepared.build_id});
        const staged = await readJson(join(installation.path, 'assets', scenePath));
        for (const key of ['arch', 'wall']) assert.deepEqual(sceneCollider(staged, key), sceneCollider(saved, key));
    }, {openSample: false});

    await rename(join(evidence, 'source'), join(evidence, 'source-unavailable'));
    const {summary: playerSummary} = await installedPlaytest(installation.path, tracePath, evidence, {timeout: 140_000});
    assert.deepEqual(playerSummary, editorSummary);
    await writeFile(join(evidence, 'mesh-collider-report.json'), JSON.stringify({build, editorSummary, playerSummary}, null, 2) + '\n');
    console.log(`Mesh collider qualification evidence: ${evidence}`);
});

async function open(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(name)})`,
        'the disposable collider workspace');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'the first native collider scene frame');
}

async function openCollider(view, key) {
    const row = `scene-entities-panel [role="treeitem"][data-key="${key}"]`;
    await view.click(row);
    await view.waitFor(snapshot + `.then(s => s.selection.length === 1 && s.selection[0] === ${JSON.stringify(key)} && !s.transaction
        && document.querySelector('${row}')?.getAttribute('aria-selected') === 'true'
        && document.querySelector('inspector-panel .object-identity h3')?.textContent.trim() === ${JSON.stringify(key)})`,
        `${key} selected in the Inspector`);
    await view.click(`${editCollider}[aria-expanded="false"]`);
    await view.waitFor(`document.querySelector('${editCollider}')?.getAttribute('aria-expanded') === 'true'
        && !!document.querySelector('${colliderEditor} label.shape:first-of-type select:not(:disabled)')`, `${key} collider draft`);
}

async function chooseShape(view, kind) {
    await view.evaluate(`(() => { const select = document.querySelector('${colliderEditor} label:first-of-type select');
        select.value = ${JSON.stringify(kind)}; select.dispatchEvent(new Event('change', {bubbles: true})); })()`);
    await view.waitFor(`document.querySelector('${colliderEditor} select')?.value === ${JSON.stringify(kind)}`,
        `${kind} draft`);
}

async function addBox(view, count) {
    await view.click(`${colliderEditor} button`, {label: 'Add Box'});
    await view.waitFor(`(() => { const parts = document.querySelectorAll('${colliderEditor} select')[1];
        return parts?.options.length === ${count} && parts.selectedIndex === ${count - 1}; })()`,
        `compound part ${count} selected`);
}

async function changeNumber(view, label, value) {
    const field = `${colliderEditor} input[aria-label=${JSON.stringify(label)}]`;
    await view.fill(field, String(value));
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await view.waitFor(`Math.abs(Number(document.querySelector(${JSON.stringify(field)})?.value) - ${value}) < .001`, label);
}

async function applyCollider(view, key, kind) {
    await view.click(`${sceneComponents} button`, {label: 'Apply Component'});
    await view.waitFor(snapshot + `.then(s => { const entity = s.document.entities.find(item => item.key === ${JSON.stringify(key)});
        const collider = entity?.collider ?? entity?.components?.find(item => item.data.kind === 'collider')?.data.collider;
        return collider?.kind === ${JSON.stringify(kind)}; })`,
        `${key} collider committed`);
    await view.waitFor(`!document.querySelector('${colliderEditor}')`, 'the applied collider draft closed');
}

async function recordRoute(view, pid, editor, tracePath) {
    await openTools(view);
    await view.click(`${tools} button`, {label: 'Record Next Play'});
    await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'armed collider route');
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s => s.settings.view === "game" && s.game_status)',
        'the game view in Play');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'the native Game frame');
    await view.send('Page.bringToFront').catch(() => undefined);
    const pointer = async (action, ...args) => JSON.parse((await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', pointerPath, String(pid), editor, action, ...args.map(String)], {timeout: 8000, windowsHide: true})).stdout);
    const aperture = await pointer('menu-focus');
    await pointer('click', Math.round(aperture.width / 2), Math.round(aperture.height / 2));
    await delay(250);
    await pointer('route-down');
    try {
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_collisions").then(s => s.shapes.find(shape => shape.entity === "walker")?.max[2] < -.35)',
            'the walker has moved through the arch and reached the wall');
        await delay(1100);
    } finally {
        await pointer('route-up');
    }
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'restored collider scene');
    await openTools(view);
    await view.click(`${tools} button`, {label: 'Export Playtest'});
    await choosePlaytestFile(pid, evidenceRoot, 'Export Playtest', tracePath);
    const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
    return view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_playtest_status', {expectedGeneration:${generation}})
        .then(s => s.recording === 'idle' && s.result)`, 'saved collider route');
}

async function openTools(view) {
    if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) {
        await view.click(`${tools} > details > summary`);
    }
}

function assertRoute(trace, samples) {
    assert.equal(trace.identity.entry_scene_id, sceneId);
    assert.ok(trace.records.some(record => record.type === 'buttons' && record.held.some(button => button.key === 'w')));
    assert.deepEqual(trace.records.filter(record => record.type === 'checkpoint').map(record => record.name), ['arch-crossed']);
    assert.ok(samples.length >= 11, 'route reached the wall and continued pressing forward');
    assert.ok(samples[0].position[2] > 5, 'walker starts before the arch');
    assert.ok(samples.some(({position}) => position[2] < 1.25), 'walker passes under the compound lintel');
    assert.ok(samples.slice(-4).every(({position: [x, y, z]}) =>
        Math.abs(x) < .025 && Math.abs(y - .9) < .035 && Math.abs(z + .6) < .025),
    `walker stays stopped in front of the wall: ${JSON.stringify(samples.slice(-4))}`);
}

function sceneCollider(scene, key) {
    const object = scene.entities.find(entity => entity.key === key);
    return object.collider ?? object.components.find(component => component.data.kind === 'collider').data.collider;
}

function assertSavedColliders(scene) {
    const arch = sceneCollider(scene, 'arch');
    assert.equal(arch.kind, 'compound');
    assert.deepEqual(arch.offset, zero);
    assert.equal(arch.parts.length, 3);
    for (const [index, offset] of [[0, [-1.25, 1.3, 0]], [1, [1.25, 1.3, 0]], [2, [0, 2.75, 0]]]) {
        assert.ok(arch.parts[index].offset.every((axis, coordinate) => Math.abs(axis - offset[coordinate]) < 1e-6));
    }
    assert.ok(Math.abs(arch.parts[2].rotation[0] - Math.PI / 18) < 1e-6);
    assert.equal(sceneCollider(scene, 'wall').kind, 'oriented_box');
}

export async function writeColliderFixture(root, baked = false, meshBaking = false) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    const archShape = baked ? {kind: 'compound', offset: zero, parts: [
        archPart([.3, 1.3, .22], [-1.25, 1.3, 0]),
        archPart([.3, 1.3, .22], [1.25, 1.3, 0]),
        archPart([1.55, .2, .28], [0, 2.75, 0], [Math.PI / 18, 0, 0]),
    ]} : box([.3, 1.3, .22]);
    const wallShape = {...box([1.8, 1.5, .18]), kind: baked ? 'oriented_box' : 'box'};
    const wallRoll = [0, 0, Math.PI / 4];
    const player = [
        mesh([.75, .23, .10, 1]), collider(box([.26, .9, .22])),
        component('motor', {kind: 'character_controller', settings: {walk_speed: 3, ground_acceleration: 30,
            air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .035,
            step_height: .15, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump'}}),
        component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}}),
    ];
    const stone = [.53, .44, .37, 1];
    const scene = {schema_version: 1, camera: {position: [5, 5, 10], pitch: -.38, yaw: -.37, vertical_fov: .87, near: .1, far: 55},
        environment: {ambient_linear: [.8, .8, .8]}, lights: [],
        bindings: {'playtest_checkpoint_arch-crossed': 'arch-sensor'},
        entities: [
            entity('floor', [0, -.24, 0], [mesh([.4, .42, .48, 1]), collider(box([.5, .5, .5]))], [18, .48, 18]),
            entity('walker', [0, .925, 5.2], player),
            entity('arch', [0, 0, 2.5], meshBaking ? [mesh(stone, 'models/arch.gltf'), collider(archShape)] : [collider(archShape)]),
            ...meshBaking ? [] : [
                entity('left-jamb', [-1.25, 1.3, 2.5], [mesh(stone)], [.6, 2.6, .44]),
                entity('right-jamb', [1.25, 1.3, 2.5], [mesh(stone)], [.6, 2.6, .44]),
                entity('lintel', [0, 2.75, 2.5], [mesh(stone)], [3.1, .4, .56], [Math.PI / 18, 0, 0]),
            ],
            entity('arch-sensor', [0, 1, 1.05], [collider({...box([.7, .98, .12]), interaction: {sensor: true}})]),
            entity('wall', [0, 1.2, -1], meshBaking ? [mesh(stone), collider(box([.5, .5, .5]))] : [collider(wallShape)],
                meshBaking ? [3.6, 3, .36] : one, wallRoll),
            ...meshBaking ? [] : [entity('wall-stone', [0, 1.2, -1], [mesh(stone)], [3.6, 3, .36], wallRoll)],
        ],
    };
    const manifest = join(root, 'project.json');
    const project = {schema_version: 1, name, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: sceneId,
        scenes: [{id: sceneId, asset_path: scenePath}], behaviors: [],
        input_profile: {schema_version: 1,
            movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
            actions: [{id: 'jump', key: 'space'}]},
    };
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(join(assets, scenePath), JSON.stringify(scene)),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    if (meshBaking) await writeArchAsset(join(assets, 'models', 'arch.gltf'));
    return manifest;
}

async function writeArchAsset(path) {
    const vertices = [], indices = [];
    const edges = [0, 2, 1, 1, 2, 3, 4, 5, 6, 5, 7, 6, 0, 1, 4, 1, 5, 4,
        2, 6, 3, 3, 6, 7, 0, 4, 2, 2, 4, 6, 1, 3, 5, 3, 7, 5];
    for (const [center, size] of [[[ -1.25, 1.3, 0], [.6, 2.6, .44]], [[1.25, 1.3, 0], [.6, 2.6, .44]],
        [[0, 2.75, 0], [3.1, .4, .56]]]) {
        const base = vertices.length;
        for (let vertex = 0; vertex < 8; vertex++) {
            vertices.push(center.map((value, axis) => value + size[axis] * ((vertex & (1 << axis)) ? .5 : -.5)));
        }
        indices.push(...edges.map(vertex => base + vertex));
    }
    const byteOffset = vertices.length * 12;
    const bin = Buffer.alloc(byteOffset + indices.length * 2);
    vertices.flat().forEach((value, index) => bin.writeFloatLE(value, index * 4));
    indices.forEach((value, index) => bin.writeUInt16LE(value, byteOffset + index * 2));
    const source = {
        asset: {version: '2.0'}, buffers: [{byteLength: bin.length, uri: `data:application/octet-stream;base64,${bin.toString('base64')}`}],
        bufferViews: [{buffer: 0, byteLength: byteOffset}, {buffer: 0, byteOffset, byteLength: indices.length * 2}],
        accessors: [{bufferView: 0, componentType: 5126, count: vertices.length, type: 'VEC3', min: [-1.55, 0, -.28], max: [1.55, 2.95, .28]},
            {bufferView: 1, componentType: 5123, count: indices.length, type: 'SCALAR'}],
        meshes: [{primitives: [{attributes: {POSITION: 0}, indices: 1}]}], nodes: [{mesh: 0}], scenes: [{nodes: [0]}], scene: 0,
    };
    await writeFile(path, JSON.stringify(source));
}

function archPart(halfExtents, offset, rotation = zero) {
    return {kind: 'oriented_box', half_extents: halfExtents, offset, rotation};
}

function box(halfExtents) {
    return {kind: 'box', half_extents: halfExtents, offset: zero};
}

function collider(shape) {
    return component('shape', {kind: 'collider', collider: shape});
}

function mesh(color, modelPath = 'models/cube.glb') {
    return component('mesh', {kind: 'mesh_renderer', model_path: modelPath, material: {base_color_factor: color}});
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function entity(key, position, components, scale = one, rotation = zero) {
    return {key, name: key, active: true, components, transform: {position, rotation, scale}};
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}

async function sha256(path) {
    return createHash('sha256').update(await readFile(path)).digest('hex');
}
