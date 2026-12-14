import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {copyFile, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const projectName = 'Hinge Authoring Fixture';
const sceneId = 'main';
const scenePath = 'scenes/main.json';
const doorPosition = [1, 0, 0];
const zero = [0, 0, 0];
const targetDegrees = 50;
const radians = degrees => degrees * Math.PI / 180;
const inspector = 'dialog[open] editor-scene-hinge-inspector';
const toolbar = 'workspace-toolbar button';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const scenePhysics = `${snapshot}.then(s => s.project.rigid_body_scenes.find(scene => scene.scene_id === "${sceneId}"))`;
const isolatedProject = {openSample: false};
const execute = promisify(execFile);

test('Scene Information authors a motorized hinge that survives Save All, reopen, Play, and export', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the current packaged Windows Editor and isolated output root' : false,
    timeout: 160_000,
}, async () => {
    let fixture;
    let savedPhysics;
    await withEditor('hinge-authoring', async ({view, root}) => {
        fixture = await writeFixture(join(root, 'project'));
        await openProject(view, fixture.manifestPath);
        const initial = await view.evaluate(scenePhysics);
        assert.deepEqual(initial.hinges ?? [], []);

        await openHinges(view);
        await pickBody(view, 'Body A', 'frame');
        await pickBody(view, 'Body B', 'door');
        await setValue(view, 'input', 'Body A anchor X (m)', 0);
        await view.click(`${inspector} button`, {label: 'Match Anchors'});
        await view.waitFor(`Number((${field('input', 'Body B anchor X (m)')})?.value) === -1`, 'the matched door anchor');
        await check(view, 'Limit rotation');
        await setValue(view, 'input', 'Minimum angle (°)', 0);
        await setValue(view, 'input', 'Maximum angle (°)', 80);
        await check(view, 'Enable motor');
        await setValue(view, 'input', 'Target angle (°)', 30);
        await setValue(view, 'input', 'Stiffness', 100);
        await setValue(view, 'input', 'Damping', 20);
        await setValue(view, 'input', 'Maximum force', 1000);
        await view.click(`${inspector} button`, {label: 'Add Hinge'});
        await waitForHinge(view, 30);
        await view.waitFor(`!!(${field('select', 'Scene hinge')})?.value`, 'the newly added hinge to be selected');
        await setValue(view, 'input', 'Target angle (°)', targetDegrees);
        await view.click(`${inspector} button`, {label: 'Apply Hinge'});
        const editedPhysics = await waitForHinge(view, targetDegrees);

        assert.deepEqual(editedPhysics.bodies, initial.bodies);
        const [hinge] = editedPhysics.hinges;
        assert.equal(hinge.body1, 'frame');
        assert.equal(hinge.body2, 'door');
        assert.deepEqual(hinge.local_anchor1, zero);
        assert.deepEqual(hinge.local_anchor2, [-1, 0, 0]);
        assert.deepEqual(hinge.local_axis, [0, 1, 0]);
        assert.equal(hinge.limits[0], 0);
        assert.ok(Math.abs(hinge.limits[1] - radians(80)) < .001);
        assert.equal(hinge.motor.stiffness, 100);
        assert.equal(hinge.motor.damping, 20);
        assert.equal(hinge.motor.max_force, 1000);
        assert.deepEqual((await readPhysics(fixture.manifestPath)).hinges ?? [], []);
        await closeHinges(view);

        await view.click(toolbar, {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty)', 'saved hinge settings');
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")',
            'Save All confirmation');
        savedPhysics = await readPhysics(fixture.manifestPath);
        assert.deepEqual(savedPhysics, editedPhysics);
        assert.equal(await readFile(fixture.sceneFile, 'utf8'), fixture.sceneBytes);
    }, isolatedProject);

    await withEditor('hinge-reopen', async ({view, root}) => {
        await openProject(view, fixture.manifestPath);
        const initial = await view.invoke('editor_snapshot');
        assert.deepEqual(initial.project.rigid_body_scenes, [savedPhysics]);
        await openHinges(view);
        await selectSavedHinge(view);
        await view.waitFor(`Math.abs(Number((${field('input', 'Target angle (°)')})?.value) - ${targetDegrees}) < .01`,
            'the reopened door motor target');
        await closeHinges(view);

        await view.click(toolbar, {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Editor Play running');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_runtime_inspect", {offset: 0, limit: 1})' +
            '.then(s => s.tick >= 108)', '108 fixed simulation ticks');
        await view.click(toolbar, {label: 'Pause'});
        const paused = await view.waitFor(snapshot + '.then(s => s.mode === "play" && s.paused && s)', 'paused Play');
        const scope = await view.invoke('editor_authoring_scope');
        const review = await view.invoke('editor_review_play_transforms', {
            expectedGeneration: scope.workspace_generation, expectedRevision: paused.revision,
        });
        const motion = review.changes.find(({key}) => key === 'door');
        assert.ok(motion, 'the motor changed the door transform');
        assert.deepEqual(motion.before.position, doorPosition);
        const [x, y, z] = motion.after.position;
        assert.ok(Math.abs(Math.hypot(x, z) - 1) < .04 && Math.abs(y) < .05, `door retained its pivot at ${[x, y, z]}`);
        assert.ok(Math.abs(Math.atan2(-z, x) - radians(targetDegrees)) < .08, `door reached its motor target at ${[x, y, z]}`);
        assert.ok(review.changes.every(({key}) => key !== 'frame'), 'the frame held its authored transform');

        await view.click(toolbar, {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && !s.project_dirty && s)',
            'authored state restored after Stop');
        assert.deepEqual(stopped.document, initial.document);
        assert.deepEqual(stopped.project.rigid_body_scenes, [savedPhysics]);

        const destination = join(root, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        const installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual(await readPhysics(join(installed.path, 'project.json')), savedPhysics);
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
        'the isolated hinge workspace');
}

async function openHinges(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.click(`${inspector} details > summary`, {label: 'Hinges'});
}

async function closeHinges(view) {
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
    await view.waitFor(`!document.querySelector(${JSON.stringify(inspector)})`, 'Scene Information closed');
}

function field(tag, name) {
    return `[...document.querySelectorAll(${JSON.stringify(`${inspector} ${tag}`)})].find(control =>
        !control.matches(':disabled') && (control.getAttribute('aria-label') === ${JSON.stringify(name)}
            || [...control.labels].some(label => {
                const caption = label.cloneNode(true);
                caption.querySelectorAll('input, select').forEach(element => element.remove());
                return caption.textContent.trim() === ${JSON.stringify(name)};
            })))`;
}

async function pickBody(view, label, key) {
    const query = field('input[role="combobox"]', label);
    const id = await view.waitFor(`(${query})?.id`, label);
    await view.fill(`input[id=${JSON.stringify(id)}]`, key);
    await view.waitFor(`document.querySelector(${JSON.stringify(`[role="listbox"][aria-label="${label} results"] [aria-selected="true"] > span`)})
        ?.textContent.trim().toLowerCase() === ${JSON.stringify(key)}`, `${key} in the ${label} results`);
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
}

async function selectSavedHinge(view) {
    const query = field('select', 'Scene hinge');
    const pair = await view.waitFor(`Array.from((${query})?.options ?? []).find(option =>
        /frame/i.test(option.text) && /door/i.test(option.text))?.value`, 'the saved frame and door hinge');
    await setValue(view, 'select', 'Scene hinge', pair);
}

async function setValue(view, tag, label, value) {
    const query = field(tag, label);
    await view.waitFor(`!!(${query})`, label);
    const text = String(value);
    assert.equal(await view.evaluate(`(() => {
        const control = ${query};
        control.value = ${JSON.stringify(text)};
        control.dispatchEvent(new Event('input', {bubbles: true}));
        control.dispatchEvent(new Event('change', {bubbles: true}));
        return control.value;
    })()`), text);
}

async function check(view, label) {
    const query = field('input[type="checkbox"]', label);
    await view.waitFor(`!!(${query})`, label);
    await view.evaluate(`(() => { const control = ${query}; if (!control.checked) control.click(); })()`);
    assert.equal(await view.evaluate(`(${query})?.checked`), true);
}

function waitForHinge(view, degrees) {
    return view.waitFor(`${scenePhysics}.then(physics => physics.hinges?.length === 1 &&
        Math.abs(physics.hinges[0].motor?.target_angle - ${radians(degrees)}) < .001 && physics)`,
        `the authored ${degrees} degree motor target`);
}

async function readPhysics(path) {
    const manifest = JSON.parse(await readFile(path, 'utf8'));
    return manifest.rigid_body_scenes.find(scene => scene.scene_id === sceneId);
}

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const scene = {
        schema_version: 8,
        camera: {position: [1, 3, 8], pitch: -.34, yaw: 0, vertical_fov: .86, near: .1, far: 60},
        environment: {ambient_linear: [.8, .8, .8]}, lights: [], bindings: {},
        entities: [
            ...piece('frame', zero, [.07, 1, .07], 'box'),
            ...piece('door', doorPosition, [1, 1, .075], 'oriented_box'),
        ],
    };
    const project = {
        schema_version: 3, name: projectName, fixed_hz: 60, max_catchup_steps: 8,
        startup_scene_id: sceneId, scenes: [{id: sceneId, asset_path: scenePath}], behaviors: [],
        rigid_body_scenes: [{
            scene_id: sceneId, gravity: [0, -9.81, 0],
            bodies: [
                {entity: 'frame', settings: {body_type: 'fixed'}},
                {entity: 'door', settings: {body_type: 'dynamic', mass: 20}},
            ],
        }],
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
