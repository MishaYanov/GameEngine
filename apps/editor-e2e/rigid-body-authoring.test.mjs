import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {copyFile, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const projectName = 'Rigid Body Authoring Fixture';
const sceneId = 'main';
const scenePath = 'scenes/main.json';
const floor = 'floor';
const crate = 'crate';
const startHeight = 2.5;
const cubeHalfHeight = .5;
const crateMass = 12.5;
const inspector = 'dialog[open] editor-scene-rigid-body-inspector';
const toolbar = 'workspace-toolbar button';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const isolatedProject = {openSample: false};
const execute = promisify(execFile);

test('Scene Information authors rigid bodies that survive Save All, reopen, Play, and export', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the current packaged Windows Editor and isolated output root' : false,
    timeout: 150_000,
}, async () => {
    let fixture;
    let authored;
    await withEditor('rigid-body-authoring', async ({view, root}) => {
        fixture = await writeFixture(join(root, 'project'));
        await openProject(view, fixture.manifestPath);
        const initial = await readJson(fixture.manifestPath);
        assert.deepEqual(initial.rigid_body_scenes ?? [], []);

        await openBody(view, floor);
        await setField(view, 'select', 'Body type', 'fixed');
        await view.click(`${inspector} button`, {label: 'Add Rigid Body'});
        await waitForBody(view, floor, 'fixed');
        await closeSceneInformation(view);

        await openBody(view, crate);
        await setField(view, 'select', 'Body type', 'dynamic');
        await view.click(`${inspector} button`, {label: 'Add Rigid Body'});
        await waitForBody(view, crate, 'dynamic');
        await setField(view, 'input', 'Mass (kg)', crateMass);
        await setField(view, 'input', 'Restitution', 0);
        await view.click(`${inspector} button`, {label: 'Apply Rigid Body'});
        await waitForBody(view, crate, 'dynamic', crateMass);
        await closeSceneInformation(view);

        const edited = await view.invoke('editor_snapshot');
        assert.ok(edited.project_dirty);
        assert.deepEqual(await readJson(fixture.manifestPath), initial);
        await view.click(toolbar, {label: 'Save All'});
        const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved project settings');
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")',
            'Save All confirmation');
        authored = (await readJson(fixture.manifestPath)).rigid_body_scenes;
        assert.deepEqual(authored, saved.project.rigid_body_scenes);
        assert.equal(authored.length, 1);
        assert.equal(authored[0].scene_id, sceneId);
        assert.deepEqual(authored[0].bodies.map(({entity}) => entity).sort(), [crate, floor]);
        assert.equal(authored[0].bodies.find(({entity}) => entity === crate).settings.mass, crateMass);
        assert.equal(await readFile(fixture.sceneFile, 'utf8'), fixture.sceneBytes);
    }, isolatedProject);

    await withEditor('rigid-body-reopen', async ({view, root}) => {
        await openProject(view, fixture.manifestPath);
        const initial = await view.invoke('editor_snapshot');
        assert.deepEqual(initial.project.rigid_body_scenes, authored);

        await openBody(view, crate);
        await view.waitFor(`(${field('select', 'Body type')})?.value === "dynamic"`, 'reopened Dynamic body type');
        await view.waitFor(`(${field('input', 'Mass (kg)')})?.value === ${JSON.stringify(String(crateMass))}`, 'reopened body mass');
        await closeSceneInformation(view);

        await view.click(toolbar, {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Editor Play running');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_runtime_inspect", {offset: 0, limit: 1})' +
            '.then(s => s.tick >= 75)', '75 fixed simulation ticks');
        await view.click(toolbar, {label: 'Pause'});
        const paused = await view.waitFor(snapshot + '.then(s => s.mode === "play" && s.paused && s)', 'paused Play');
        const scope = await view.invoke('editor_authoring_scope');
        const review = await view.invoke('editor_review_play_transforms', {
            expectedGeneration: scope.workspace_generation,
            expectedRevision: paused.revision,
        });
        const motion = review.changes.find(({key}) => key === crate);
        assert.ok(motion, 'the authored Dynamic crate changed position');
        assert.equal(motion.before.position[1], startHeight);
        assert.ok(Math.abs(motion.after.position[1] - cubeHalfHeight) < .08,
            `the crate settled on the fixed floor, got Y=${motion.after.position[1]}`);
        assert.ok(review.changes.every(({key}) => key !== floor), 'the fixed floor held its authored transform');

        await view.click(toolbar, {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && !s.project_dirty && s)',
            'authored state restored after Stop');
        assert.deepEqual(stopped.document, initial.document);
        assert.deepEqual(stopped.project.rigid_body_scenes, authored);

        const destination = join(root, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        const installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const exported = await readJson(join(installed.path, 'project.json'));
        assert.deepEqual(exported.rigid_body_scenes, authored);
        const player = await execute(join(installed.path, 'game.exe'), ['--smoke-test'], {
            cwd: installed.path, timeout: 45_000, windowsHide: true, env: {
                ...process.env, APPDATA: join(root, 'appdata'), LOCALAPPDATA: join(root, 'local'),
                TEMP: join(root, 'temp'), TMP: join(root, 'temp'), ENGINE_LOG_DIR: join(root, 'logs'),
            },
        });
        assert.match(player.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    }, isolatedProject);
});

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`,
        'the isolated rigid body workspace');
}

async function openBody(view, key) {
    await view.click(`scene-entities-panel [role="treeitem"][data-key="${key}"]`);
    await view.waitFor(`${snapshot}.then(s => s.selection.length === 1 && s.selection[0] === ${JSON.stringify(key)})`,
        `the selected ${key}`);
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    const details = `${inspector} details`;
    await view.waitFor(`!!document.querySelector(${JSON.stringify(details)})`, 'the Rigid Bodies section');
    if (!await view.evaluate(`document.querySelector(${JSON.stringify(details)}).open`)) {
        await view.click(`${details} > summary`, {label: 'Rigid Bodies'});
    }
}

async function closeSceneInformation(view) {
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
    await view.waitFor(`!document.querySelector(${JSON.stringify(inspector)})`, 'Scene Information closed');
}

function field(tag, name) {
    return `[...document.querySelectorAll(${JSON.stringify(`${inspector} ${tag}`)})].find(control =>
        !control.matches(':disabled') && [...control.labels].some(label => {
            const caption = label.cloneNode(true);
            caption.querySelectorAll('input, select').forEach(element => element.remove());
            return caption.textContent.trim() === ${JSON.stringify(name)};
        }))`;
}

async function setField(view, tag, name, value) {
    const query = field(tag, name);
    await view.waitFor(`!!(${query})`, name);
    const text = String(value);
    assert.equal(await view.evaluate(`(() => {
        const control = ${query};
        control.value = ${JSON.stringify(text)};
        control.dispatchEvent(new Event('input', {bubbles: true}));
        control.dispatchEvent(new Event('change', {bubbles: true}));
        return control.value;
    })()`), text);
}

async function waitForBody(view, key, kind, mass) {
    const authoredBody = `${snapshot}.then(s => s.project.rigid_body_scenes?.find(scene => scene.scene_id === ${JSON.stringify(sceneId)})
        ?.bodies.find(body => body.entity === ${JSON.stringify(key)})?.settings)`;
    await view.waitFor(`${authoredBody}.then(settings => settings?.body_type === ${JSON.stringify(kind)}` +
        (mass === undefined ? ')' : ` && settings.mass === ${mass})`), `the authored ${kind} ${key}`);
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const scene = {
        schema_version: 1,
        camera: {position: [1, 3, 8], pitch: -.34, yaw: 0, vertical_fov: .86, near: .1, far: 60},
        environment: {ambient_linear: [.8, .8, .8]}, lights: [], bindings: {},
        entities: [
            ...piece(floor, [0, -.5, 0], [6, .5, 6], 'box'),
            ...piece(crate, [0, startHeight, 0], [.5, cubeHalfHeight, .5], 'oriented_box'),
        ],
    };
    const project = {
        schema_version: 1, name: projectName, fixed_hz: 60, max_catchup_steps: 8,
        startup_scene_id: sceneId, scenes: [{id: sceneId, asset_path: scenePath}], behaviors: [],
    };
    const manifestPath = join(root, 'project.json');
    const sceneFile = join(assets, scenePath);
    const sceneBytes = JSON.stringify(scene);
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(sceneFile, sceneBytes),
        writeFile(manifestPath, JSON.stringify(project)),
    ]);
    return {manifestPath, sceneFile, sceneBytes};
}

function piece(key, position, halfExtents, colliderKind) {
    const zero = [0, 0, 0];
    return [
        {
            key, name: key, active: true, transform: {position, rotation: zero, scale: [1, 1, 1]},
            components: [component('shape', {kind: 'collider', collider: {kind: colliderKind, half_extents: halfExtents, offset: zero}})],
        },
        {
            key: `${key}-visual`, name: `${key}-visual`, parent: key, active: true,
            transform: {position: zero, rotation: zero, scale: halfExtents.map(value => 2 * value)},
            components: [component('display', {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: [.6, .45, .3, 1]}})],
        },
    ];
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}
