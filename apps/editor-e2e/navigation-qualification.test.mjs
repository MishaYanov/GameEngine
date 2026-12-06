import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';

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
        schema_version: 8, camera: {position: [3, 5, 9], pitch: -.43, yaw: .25, vertical_fov: .87, near: .1, far: 55},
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
    const project = {schema_version: 3, name, fixed_hz: 60, max_catchup_steps: 8, startup_scene_id: 'court',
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
