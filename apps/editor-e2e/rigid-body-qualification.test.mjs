import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';

const fixtureName = 'Rigid Body Qualification';
const zero = [0, 0, 0];
const scales = [1, 1, 1];
const main = 'main';
const observer = 'position-observer';
const fixed = {body_type: 'fixed'};
const verifiedTick = 108;
const cases = [
    {
        id: 'settling-crate',
        gravity: [0, -9.81, 0],
        floor: true,
        actor: 'crate',
        pieces: [
            piece('crate', [0, 2.5, 0], box([.5, .5, .5], 'oriented_box'),
                {mass: 15, friction: .8, initial_linear_velocity: [2, 0, 0]}, [.75, .33, .11, 1]),
        ],
        verify(samples) {
            assert.ok(samples[0].position[1] > 2.45, 'crate starts over the floor');
            assert.ok(samples.some(({position}) => position[1] > .6 && position[1] < 2.2), 'gravity lowers the crate');
            const settled = samples.slice(-3);
            assert.ok(settled.every(({position}) => Math.abs(position[1] - .5) < .04),
                'crate settles at its half-height above the floor');
            assert.ok(settled.every(({position: [x]}) => x > .5 && x < 2.5), 'the moving crate stops due to contact friction');
            assert.ok(Math.abs(settled[0].position[0] - settled.at(-1).position[0]) < .05);
        },
    },
    {
        id: 'hinged-door',
        gravity: [0, -9.81, 0],
        actor: 'door',
        pieces: [
            piece('frame', [0, 0, 0], box([.07, 1, .07]), fixed, [.36, .39, .44, 1]),
            piece('door', [1, 0, 0], box([1, 1, .075], 'oriented_box'), {mass: 20}, [.7, .3, .1, 1]),
        ],
        hinges: [{
            body1: 'frame', body2: 'door', local_anchor1: zero, local_anchor2: [-1, 0, 0],
            local_axis: [0, 1, 0], limits: [0, 1.2],
            motor: {target_angle: .9, stiffness: 100, damping: 20, max_force: 1000},
        }],
        verify(samples) {
            assert.ok(Math.abs(samples[0].position[0] - 1) < .03, 'door starts closed');
            assert.ok(samples.every(({position: [x, y, z]}) =>
                Math.abs(Math.hypot(x, z) - 1) < .04 && Math.abs(y) < .05), 'hinge preserves the pivot and height');
            const [x, , z] = samples.at(-1).position;
            assert.ok(Math.abs(Math.atan2(-z, x) - .9) < .08, 'door motor reaches its requested open angle');
        },
    },
    {
        id: 'continuous-collision',
        gravity: zero,
        actor: 'moving-test-body',
        pieces: [
            piece('wall', [0, 0, 0], box([.025, 7, 7], 'oriented_box'), {body_type: 'kinematic'}, [.36, .39, .44, 1]),
            piece('moving-test-body', [-5, 0, 0], {kind: 'sphere', radius: .1, offset: zero},
                {initial_linear_velocity: [600, 0, 0], continuous_collision: true}, [.75, .33, .11, 1]),
        ],
        verify(samples) {
            assert.ok(samples[0].position[0] < -4.9, 'fast body starts in front of the wall');
            assert.ok(samples.slice(1).every(({position: [x]}) => x < -.06 && x > -.3),
                'fast body reaches and stays on the near side of the thin wall');
        },
    },
];

test('Authored crate, hinge, and fast collision agree in native Editor Play and the standalone Player', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the current packaged Windows Editor and isolated output root' : false,
    timeout: 300_000,
}, async () => {
    const fixtures = [];
    const build = {
        editor_sha256: await hash(join(packageDirectory, 'game-engine-editor.exe')),
        player_sha256: await hash(join(packageDirectory, 'release/player/game.exe')),
    };
    let reportRoot;
    await withEditor('rigid-body', async ({view, root, pid}) => {
        reportRoot = root;
        let revision = null;
        for (const scenario of cases) {
            const evidence = join(root, scenario.id);
            const source = join(evidence, 'source');
            const manifestPath = await writeFixture(source, scenario);
            await view.invoke('editor_open_project', {manifestPath, expectedRevision: revision, discardUnsaved: false});
            await view.evaluate('location.replace("/editor?rigidbody=" + performance.now()); true');
            await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(scenario.id)})`,
                'the isolated physics fixture');
            const before = await view.invoke('editor_snapshot');
            assert.equal(before.project.rigid_body_scenes.length, 1);
            assert.equal(before.mode, 'edit');

            if (!await view.evaluate('document.querySelector("editor-playtest-tools > details")?.open')) {
                await view.click('editor-playtest-tools > details > summary');
            }
            await view.click('editor-playtest-tools button', {label: 'Record Next Play'});
            await view.waitFor('document.querySelector("editor-playtest-tools")?.innerText.includes("Recording is armed.")',
                'rigid body recording armed');
            await view.click('workspace-toolbar button', {label: 'Play'});
            await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s => s.settings.view === "game" && s.game_status)',
                'the running game view');
            await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
                'rendered Play viewport');
            // The native viewport may process fewer fixed steps than wall time while other jobs run.
            await delay(7000);
            await view.click('workspace-toolbar button', {label: 'Stop'});
            const after = await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_snapshot").then(s => s.mode === "edit" && !s.dirty && s)',
                'authored physics fixture restored after Play');
            assert.deepEqual(after.document, before.document);
            revision = after.revision;

            if (!await view.evaluate('document.querySelector("editor-playtest-tools > details")?.open')) {
                await view.click('editor-playtest-tools > details > summary');
            }
            await view.click('editor-playtest-tools button', {label: 'Export Playtest'});
            const tracePath = join(evidence, 'editor-playtest.json');
            await choosePlaytestFile(pid, root, 'Export Playtest', tracePath);
            const scope = await view.invoke('editor_authoring_scope');
            const editorSummary = await view.waitFor(
                `window.__TAURI_INTERNALS__.invoke("editor_playtest_status",{expectedGeneration:${scope.workspace_generation}}).then(s=>s.recording==="idle" && s.result)`,
                'recorded motion trace exported');
            const trace = JSON.parse(await readFile(tracePath, 'utf8'));
            const samples = trace.records.filter(record => record.type === 'position' && record.actor === observer);
            const prefixEnd = trace.records.findIndex(record =>
                record.type === 'position' && record.actor === observer && record.tick === verifiedTick);
            assert.ok(prefixEnd >= 0, `${scenario.id} recorded only ${samples.length} actor samples`);
            const replaySamples = samples.filter(sample => sample.tick <= verifiedTick);
            scenario.verify(replaySamples);
            // Keep the full recording. Play only the verified prefix in the native Player,
            // which advances one fixed simulation step per presented frame.
            const replayPath = join(evidence, 'player-replay.json');
            await writeFile(replayPath, JSON.stringify({...trace, records: trace.records.slice(0, prefixEnd + 1)}));

            const destination = join(evidence, 'export');
            await mkdir(destination);
            const prepared = await view.invoke('editor_prepare_project_build', {expectedRevision: revision, destination});
            const installation = await view.invoke('editor_finish_project_build', {buildId: prepared.build_id});
            fixtures.push({
                id: scenario.id, evidence, source, tracePath, replayPath, samples, replaySamples,
                editorSummary, installation: installation.path,
            });
        }
    }, {openSample: false});

    for (const fixture of fixtures) {
        await rename(fixture.source, join(fixture.evidence, 'source-unavailable'));
        const {summary} = await installedPlaytest(fixture.installation, fixture.replayPath, fixture.evidence, {timeout: 80_000});
        assert.deepEqual(summary.identity, fixture.editorSummary.identity, fixture.id);
        assert.equal(summary.elapsed_ticks, verifiedTick, fixture.id);
        assert.equal(summary.position_samples, fixture.replaySamples.length, fixture.id);
        fixture.playerSummary = summary;
    }
    await writeFile(join(reportRoot, 'rigid-body-report.json'), JSON.stringify({build, fixtures}, null, 2) + '\n');
    console.log(`Rigid body qualification evidence: ${reportRoot}`);
});

function hash(path) {
    return readFile(path).then(bytes => createHash('sha256').update(bytes).digest('hex'));
}

async function writeFixture(root, scenario) {
    const assets = join(root, 'assets');
    const scenePath = 'scenes/main.json';
    await Promise.all(['models', 'scenes'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const sizedPieces = scenario.floor ? [
        piece('floor', [0, -.5, 0], box([6, .5, 6]), {body_type: 'fixed', friction: .8}, [.36, .39, .44, 1]),
        ...scenario.pieces,
    ] : scenario.pieces;
    const entities = sizedPieces.flatMap(({entity, visual}) => [entity, visual]);
    entities.push({
        key: observer, name: observer, parent: scenario.actor, active: true, components: [],
        transform: {position: zero, rotation: zero, scale: scales},
    });
    const scene = {
        schema_version: 8, camera: {position: [1, 3, 8], pitch: -.34, yaw: 0, vertical_fov: .86, near: .1, far: 60},
        environment: {ambient_linear: [.8, .8, .8]}, lights: [], bindings: {}, entities,
    };
    const project = {
        schema_version: 3, name: `${fixtureName} ${scenario.id}`, fixed_hz: 60, max_catchup_steps: 8,
        startup_scene_id: main, scenes: [{id: main, asset_path: scenePath}],
        behaviors: [{scene_id: main, behavior: {kind: 'controlled_move', entity: observer, speed: 0}}],
        rigid_body_scenes: [{
            scene_id: main, gravity: scenario.gravity,
            bodies: sizedPieces.map(({entity, settings}) => ({entity: entity.key, settings})),
            hinges: scenario.hinges || [],
        }],
    };
    const manifest = join(root, 'project.json');
    await Promise.all([
        copyFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url), join(assets, 'models/cube.glb')),
        writeFile(join(assets, scenePath), JSON.stringify(scene)),
        writeFile(manifest, JSON.stringify(project)),
    ]);
    return manifest;
}

function piece(key, position, collider, settings, color) {
    const scale = collider.half_extents
        ? collider.half_extents.map(value => 2 * value)
        : [2 * collider.radius, 2 * collider.radius, 2 * collider.radius];
    return {
        settings,
        entity: {
            key, name: key, active: true, transform: {position, rotation: zero, scale: scales},
            components: [component('shape', {kind: 'collider', collider})],
        },
        visual: {
            key: key + '-visual', name: key + '-visual', active: true, parent: key,
            transform: {position: zero, rotation: zero, scale},
            components: [component('display', {kind: 'mesh_renderer', model_path: 'models/cube.glb', material: {base_color_factor: color}})],
        },
    };
}

function box(halfExtents, kind = 'box') {
    return {kind, half_extents: halfExtents, offset: zero};
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}
