import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';
import {writeTerrainTraversalFixture} from './terrain-traversal-fixture.mjs';

const name = 'Navigation Qualification';
const scenePath = 'scenes/court.json';
const tools = 'editor-playtest-tools';
const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const zero = [0, 0, 0];
const one = [1, 1, 1];

test('An authored NPC follows the bypass around a closed gate and up a step in both play modes', {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 220_000,
}, async () => {
    let evidence, installation, tracePath, editor, samples;
    await withEditor('navigation-follower', async ({view, root, pid}) => {
        evidence = root;
        const source = join(evidence, 'source');
        const manifest = await writeNavigationFixture(source);
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(name)})`, 'navigation fixture');
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        await view.fill('editor-scene-navigation-inspector textarea', JSON.stringify(navigation));
        await view.click('editor-scene-navigation-inspector button', {label: 'Bake navigation'});
        await view.waitFor(snapshot + '.then(s => s.document.navigation?.followers[0]?.actor === "npc")', 'navigation follower saved in the document');
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.transaction)', 'navigation changes persisted');
        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        await view.click(`${tools} button`, {label: 'Record Next Play'});
        await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'route recording armed');
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)', 'native Game frame');
        await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_collisions').then(s => {
            const npc = s.shapes.find(o => o.entity === 'npc');
            return npc && npc.max[0] >= 2.09 && npc.max[2] <= .45;
        })`, 'NPC at its destination');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'authored navigation restored after Play');
        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        tracePath = join(evidence, 'editor-route.json');
        await view.click(`${tools} button`, {label: 'Export Playtest'});
        await choosePlaytestFile(pid, evidenceRoot, 'Export Playtest', tracePath);
        const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
        editor = await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_playtest_status',{expectedGeneration:${generation}})
            .then(s => s.recording === 'idle' && s.result)`, 'navigation route recorded');
        const trace = await readJson(tracePath);
        samples = trace.records.filter(record => record.type === 'position' && record.actor === 'observer');
        assert.ok(samples[0].position[0] < -1.9);
        assert.ok(samples.some(sample => sample.position[2] > 2.0), 'actual path visits the bypass');
        assert.ok(samples.some(sample => sample.position[0] > 1.85 && Math.abs(sample.position[1] - .63) < .02), 'motor moves up the step');
        const {revision: expectedRevision} = await view.invoke('editor_snapshot');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual((await readJson(join(installation.path, 'assets', scenePath))).navigation, navigation);
    }, {openSample: false});
    await rename(join(evidence, 'source'), join(evidence, 'source-unavailable'));
    const {summary: player} = await installedPlaytest(installation.path, tracePath, evidence, {timeout: 140_000});
    assert.deepEqual(player, editor);
    const build = Object.fromEntries(await Promise.all([
        ['editor', 'game-engine-editor.exe'], ['player', 'release/player/game.exe'],
    ].map(async ([id, path]) => [id, createHash('sha256').update(await readFile(join(packageDirectory, path))).digest('hex')])));
    await writeFile(join(evidence, 'navigation-report.json'), JSON.stringify({build, editor, player, samples}, null, 2) + '\n');
});

test('A selected box floor becomes a reviewed navigation cell before Save All', {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 65_000,
}, async () => {
    await withEditor('navigation-floor-bake', async ({view, root}) => {
        const manifestPath = await writeNavigationFixture(root);
        await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        const floor = 'scene-entities-panel [role="treeitem"][data-key="lower-floor"]';
        await view.waitFor(`document.querySelector('${floor}')`, 'lower floor in the scene hierarchy');
        await view.click(floor);
        await view.waitFor(snapshot + '.then(s => s.selection?.[0] === "lower-floor")', 'lower floor selection');
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        const panel = 'editor-scene-navigation-inspector';
        await view.fill('#navigation-clearance', '2.5');
        await view.click(`${panel} button`, {label: 'Add Selected Floors'});
        await view.waitFor(`document.querySelector('${panel} [role="status"]')?.textContent.includes('Added 1 selected floor cells')`, 'native floor draft');
        assert.equal(await view.evaluate(snapshot + '.then(s => !s.document.navigation && !s.dirty)'), true);
        const draft = await view.evaluate('JSON.parse(document.querySelector("#navigation-source").value)');
        assert.deepEqual(draft.cells, [{id: 'lower-floor', min: [-4, -2], max: [0, 5], floor_y: 0, ceiling_y: 2.5}]);
        await view.click(`${panel} button`, {label: 'Bake navigation'});
        await view.waitFor(snapshot + '.then(s => s.document.navigation?.cells[0]?.id === "lower-floor" && s.dirty)', 'floor bake applied');
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.transaction)', 'floor bake saved');
        const persisted = await readJson(join(root, 'assets', scenePath));
        assert.deepEqual(persisted.navigation.cells, draft.cells);
        await writeFile(join(root, 'floor-bake-report.json'), JSON.stringify({draft, persisted: persisted.navigation}, null, 2) + '\n');
    }, {openSample: false});
});

test('Collision-derived navigation routes around an obstacle in Editor Play and the exported Player', {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 165_000,
}, async () => {
    let source, installation, root, tracePath, recorded;
    await withEditor('navigation-collision', async ({view, root: evidence, pid}) => {
        root = evidence;
        source = join(root, 'source');
        const manifestPath = await writeNavigationFixture(source);
        await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(name)})`, 'collision navigation fixture');
        const keys = ['lower-floor', 'upper-floor'];
        const {revision} = await view.invoke('editor_snapshot');
        await view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command: {type: 'select', keys}}});
        await view.waitFor(`${snapshot}.then(s => s.selection.length === 2)`, 'both collision floors selected');

        const inspector = 'editor-scene-navigation-inspector';
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        await view.fill('#navigation-source', JSON.stringify({...navigation, gates: []}));
        await view.click(`${inspector} button`, {label: 'Replace Draft Cells from Collision'});
        await view.waitFor(`document.querySelector('${inspector} [role="status"]')?.textContent.includes('collision-derived cells')`,
            'the reviewed collision-derived layout');
        assert.equal(await view.evaluate(`${snapshot}.then(s => !s.document.navigation && !s.dirty)`), true);
        const draft = await view.evaluate('JSON.parse(document.querySelector("#navigation-source").value)');
        assert.deepEqual(draft.followers, navigation.followers);
        assert.ok(draft.cells.length > 2);
        assert.ok(draft.cells.every(({min, max}) => max[0] <= -.0799 || min[0] >= .0799 || max[1] <= -1 || min[1] >= 1),
            'no drafted cell crosses into the solid blocker');
        await view.click(`${inspector} button`, {label: 'Bake navigation'});
        await view.waitFor(`${snapshot}.then(s => s.document.navigation?.cells[0]?.id.startsWith('box-layout/') && s.dirty)`,
            'the collision layout applied');
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.transaction)`, 'the collision layout saved');
        const persisted = (await readJson(join(source, 'assets', scenePath))).navigation;
        assert.deepEqual(persisted.cells, draft.cells);

        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        await view.click(`${tools} button`, {label: 'Record Next Play'});
        await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'collision route recording armed');
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_collisions').then(s => {
            const npc = s.shapes.find(shape => shape.entity === 'npc');
            return npc && npc.min[0] >= 1.68 && npc.max[2] <= .4 && npc.min[2] >= -.4;
        })`, 'the follower at the destination');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${snapshot}.then(s => s.mode === 'edit' && !s.dirty && s)`, 'the authored scene after Play');
        tracePath = join(root, 'collision-route.json');
        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        await view.click(`${tools} button`, {label: 'Export Playtest'});
        await choosePlaytestFile(pid, root, 'Export Playtest', tracePath);
        const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
        recorded = await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_playtest_status', {expectedGeneration: ${generation}})
            .then(s => s.recording === 'idle' && s.result)`, 'collision route recording complete');
        const positions = (await readJson(tracePath)).records.filter(record => record.type === 'position' && record.actor === 'observer');
        assert.ok(positions.some(record => Math.abs(record.position[2]) > 1.2), 'the actual follower went around the obstacle');
        const destination = join(root, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual((await readJson(join(installation.path, 'assets', scenePath))).navigation, persisted);
    }, {openSample: false});
    await rename(source, join(root, 'source-unavailable'));
    const {summary} = await installedPlaytest(installation.path, tracePath, root, {timeout: 85_000});
    assert.deepEqual(summary, recorded);
});

test('Mesh and terrain navigation follows uneven slopes in the Editor and exported Player', {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 165_000,
}, async () => {
    let evidence, trace, installation, recorded;
    await withEditor('navigation-mesh-terrain', async ({view, root, pid}) => {
        evidence = root;
        const source = join(root, 'source');
        const fixture = await writeMixedGeometryFixture(source);
        await view.invoke('editor_open_project', {manifestPath: fixture.manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Mixed Geometry Navigation")',
            'the mesh and terrain workspace');
        const {revision} = await view.invoke('editor_snapshot');
        await view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command: {
            type: 'select', keys: ['deck', 'ground-1'],
        }}});
        await view.waitFor(`${snapshot}.then(s => s.selection.length === 2)`, 'both geometry floors selected');
        const inspector = 'editor-scene-navigation-inspector';
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        await view.fill('#navigation-source', JSON.stringify({...navigation, gates: []}));
        await view.click(`${inspector} button`, {label: 'Replace Draft Cells from Collision'});
        await view.waitFor(`document.querySelector('${inspector} [role="status"]')?.textContent.includes('4 collision-derived cells')`,
            'the irregular deck faces and the two terrain grades');
        const draft = await view.evaluate('JSON.parse(document.querySelector("#navigation-source").value)');
        const terrain = draft.cells.filter(cell => cell.min[0] === -2).toSorted((left, right) => left.min[1] - right.min[1]);
        assert.deepEqual(terrain.map(cell => [cell.min, cell.max, cell.floor_y, cell.ceiling_y]),
            [[[-2, 4], [2, 6], 0, 3.5], [[-2, 6], [2, 8], 0, 3]]);
        assert.ok(terrain[0].surface.some(([, height]) => height === .5));
        const deck = draft.cells.filter(cell => cell.min[0] === 2);
        assert.equal(deck.length, 2);
        assert.ok(deck.every(cell => cell.surface.length === 3) && deck.some(cell => cell.surface.some(([, height]) => height === 1)));
        assert.deepEqual(draft.followers, navigation.followers);
        await view.click(`${inspector} button`, {label: 'Bake navigation'});
        await view.waitFor(`${snapshot}.then(s => s.dirty && s.document.navigation?.cells.length === 4)`, 'the mixed layout applied');
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(`${snapshot}.then(s => !s.dirty && !s.transaction)`, 'the mixed layout saved');
        const saved = (await readJson(join(source, 'assets', fixture.scenePath))).navigation;
        assert.deepEqual(saved.cells, draft.cells);

        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        await view.click(`${tools} button`, {label: 'Record Next Play'});
        await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'mesh and terrain replay armed');
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_collisions').then(s => {
            const npc = s.shapes.find(shape => shape.entity === 'npc');
            return npc && npc.max[0] < -.95 && Math.abs(npc.min[1] - .25) < .045 && Math.abs((npc.min[2] + npc.max[2]) / 2 - 5) < .18;
        })`, 'the follower reaches the goal on the terrain incline');
        const arrived = await view.invoke('editor_runtime_inspect', {offset: 0, limit: 1});
        await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_runtime_inspect', {offset: 0, limit: 1})
            .then(s => s.run_id === ${JSON.stringify(arrived.run_id)} && s.tick >= ${arrived.tick + 24})`,
            'two recorded position intervals after arrival');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${snapshot}.then(s => s.mode === 'edit' && !s.dirty && s)`, 'the saved edit scene restored');
        trace = join(root, 'mesh-terrain-route.json');
        if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) await view.click(`${tools} summary`);
        await view.click(`${tools} button`, {label: 'Export Playtest'});
        await choosePlaytestFile(pid, root, 'Export Playtest', trace);
        const {workspace_generation: generation} = await view.invoke('editor_authoring_scope');
        recorded = await view.waitFor(`window.__TAURI_INTERNALS__.invoke('editor_playtest_status', {expectedGeneration: ${generation}})
            .then(s => s.recording === 'idle' && s.result)`, 'mesh and terrain route recorded');
        const samples = (await readJson(trace)).records.filter(record => record.type === 'position' && record.actor === 'observer');
        assert.ok(samples[0].position[0] > 3.8 && samples[0].position[1] > .8);
        assert.ok(samples.some(({position}) => position[0] < 1 && position[2] > 6.1 && Math.abs(position[1] - .45) < .02));
        assert.ok(samples.some(({position}) => position[0] < -1.1 && position[2] < 5.3 && position[1] > .63));
        assert.ok(samples.every(({position}) => position[1] > .43), 'follower stays grounded on both surfaces');
        const destination = join(root, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual((await readJson(join(installation.path, 'assets', fixture.scenePath))).navigation, saved);
    }, {openSample: false});
    await rename(join(evidence, 'source'), join(evidence, 'source-unavailable'));
    const {summary} = await installedPlaytest(installation.path, trace, evidence, {timeout: 85_000});
    assert.deepEqual(summary, recorded);
});

async function writeMixedGeometryFixture(root) {
    const manifest = await writeTerrainTraversalFixture(root);
    const project = await readJson(manifest);
    const entry = project.scenes.find(item => item.id === project.startup_scene_id);
    const sceneFile = join(root, 'assets', entry.asset_path);
    const scene = await readJson(sceneFile);
    const terrain = scene.entities.find(object => object.key === 'ground-1');
    const motor = scene.entities.find(object => object.key === 'walker').components
        .find(item => item.data.kind === 'character_controller');
    motor.data.settings.walk_speed = 3;
    const deck = entity('deck', zero, [component('deck-shape', {kind: 'collider', collider: {
        kind: 'static_tri_mesh', vertices: [[2, 0, 6], [6, 1, 6], [2, 0, 8], [6, .75, 8]], indices: [0, 2, 3, 0, 3, 1],
    }})]);
    scene.camera = {position: [2, 4, 13], pitch: -.43, yaw: 0, vertical_fov: .87, near: .1, far: 55};
    const body = component('body', {kind: 'collider', collider: {kind: 'box', half_extents: [.2, .45, .2], offset: zero}});
    scene.entities = [terrain, deck,
        entity('npc', [4, .901, 7], [body, motor]),
        {...entity('observer', zero, []), parent: 'npc'},
        entity('goal', [-1.25, .25, 5], []),
    ];
    delete project.world_regions;
    project.name = 'Mixed Geometry Navigation';
    project.scenes = [entry];
    project.behaviors = [{scene_id: entry.id, behavior: {kind: 'controlled_move', entity: 'observer', speed: 0}}];
    await Promise.all([writeFile(sceneFile, JSON.stringify(scene)), writeFile(manifest, JSON.stringify(project))]);
    return {manifest, scenePath: entry.asset_path};
}

const cell = (id, min, max, floor_y) => ({id, min, max, floor_y, ceiling_y: 3});
const navigation = {
    schema_version: 1,
    cells: [cell('court', [-4, -2], [0, 2], 0), cell('hall', [0, -2], [4, 2], .18),
        cell('court-bypass', [-4, 2], [0, 5], 0), cell('hall-bypass', [0, 2], [4, 5], .18)],
    gates: [{entity: 'gate', cells: ['court', 'hall'], opening: [-1, 1]}],
    followers: [{actor: 'npc', destination: 'goal', arrival_radius: .1}],
};

export async function writeNavigationFixture(root, baked = false) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    const box = half_extents => component('shape', {kind: 'collider', collider: {kind: 'box', half_extents, offset: zero}});
    const mesh = color => component('display', {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: color}});
    const surface = (key, position, half, color) => [entity(key, position, [box(half)]),
        {...entity(key + '-visual', zero, [mesh(color)], half.map(size => size * 2)), parent: key}];
    const scene = {
        schema_version: 1, camera: {position: [3, 5, 9], pitch: -.43, yaw: .25, vertical_fov: .87, near: .1, far: 55},
        ...(baked ? {navigation} : {}),
        environment: {ambient_linear: [.8, .8, .8]}, lights: [], bindings: {},
        entities: [
            entity('npc', [-2, .4501, 0], [box([.2, .45, .2]), component('motor', {kind: 'character_controller', settings: {
                walk_speed: 3, ground_acceleration: 30, air_acceleration: 8, gravity: 20, max_fall_speed: 30,
                jump_speed: 7, ground_probe: .035, step_height: .2, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump',
            }})]),
            {...entity('npc-visual', zero, [mesh([.75, .23, .1, 1])], [.4, .9, .4]), parent: 'npc'},
            {...entity('observer', zero, []), parent: 'npc'},
            entity('goal', [2, .18, 0], []),
            ...surface('gate', [0, 1, 0], [.08, 1, 1], [.52, .23, .18, 1]),
            ...surface('lower-floor', [-2, -.25, 1.5], [2, .25, 3.5], [.4, .42, .48, 1]),
            ...surface('upper-floor', [2, -.07, 1.5], [2, .25, 3.5], [.44, .47, .51, 1]),
        ],
    };
    const manifest = join(root, 'project.json');
    const project = {schema_version: 1, name, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: 'court',
        scenes: [{id: 'court', asset_path: scenePath}],
        behaviors: [{scene_id: 'court', behavior: {kind: 'controlled_move', entity: 'observer', speed: 0}}],
        input_profile: {schema_version: 1,
            movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
            actions: [{id: 'jump', key: 'space'}]},
    };
    await Promise.all([copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(join(assets, scenePath), JSON.stringify(scene)), writeFile(manifest, JSON.stringify(project))]);
    return manifest;
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function entity(key, position, components, scale = one) {
    return {key, name: key, active: true, components, transform: {position, rotation: zero, scale}};
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}
