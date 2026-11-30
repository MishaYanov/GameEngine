import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {cp, mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {createInterface} from 'node:readline';
import {dirname, isAbsolute, join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const fixture = process.env.GAME_ENGINE_WORLD_FIXTURE;
const priorRecording = process.env.GAME_ENGINE_WORLD_ROUTE_RECORDING;
const options = {
    skip: process.platform !== 'win32' || !packageDirectory || !fixture
        ? 'Set the Windows Editor package, D: QA root, and external Greatwood manifest' : false,
    timeout: 300_000,
};
const fromCell = 'cell-f03';
const intoCell = 'cell-e03';
const boundaryZ = 1000;
const releaseZ = 815;
const nativeInput = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);
const invoke = 'window.__TAURI_INTERNALS__.invoke';

async function until(read, description, timeoutMs = 20_000) {
    const deadline = performance.now() + timeoutMs;
    while (performance.now() < deadline) {
        const value = await read();
        if (value) return value;
        await delay(45);
    }
    throw new Error('Did not reach ' + description);
}

async function input(pid, image, action, ...arguments_) {
    const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
    const {stdout} = await execute(python, [
        '-B', nativeInput, String(pid), image, action, ...arguments_.map(String),
    ], {timeout: 5000, windowsHide: true});
    const target = JSON.parse(stdout);
    assert.equal(target.pid, pid);
    return target;
}

async function focusWindow(pid, image, action, name) {
    return until(async () => {
        try {
            return await input(pid, image, action);
        } catch (error) {
            if (!String(error.message).includes('in the foreground')) throw error;
        }
    }, name + ' foreground focus', 45_000);
}

function validateSample(entry, expectedWorld) {
    assert.equal(entry.scene_id, expectedWorld);
    assert.ok(entry.run_id && Number.isInteger(entry.scene_generation));
    assert.ok(Number.isInteger(entry.focus?.tick));
    assert.ok(entry.focus.position.every(Number.isFinite));
}

function verifyRoute(samples, world) {
    const [first] = samples;
    assert.ok(first, 'The route has a starting pose');
    assert.ok(first.focus.position[2] > boundaryZ && first.resident_regions.includes(fromCell));
    let crossed = false;
    let retired = false;
    let lastTick = first.focus.tick;
    for (const sample of samples) {
        validateSample(sample, world);
        assert.equal(sample.run_id, first.run_id, 'The Play run must survive the boundary crossing');
        assert.equal(sample.scene_generation, first.scene_generation, 'The persistent scene must stay active');
        assert.ok(sample.focus.tick >= lastTick, 'Committed tick numbers must increase');
        assert.equal(sample.focus.grounded, true, 'Lost ground support at tick ' + sample.focus.tick);
        lastTick = sample.focus.tick;
        if (sample.focus.position[2] < boundaryZ - 1) {
            assert.ok(sample.resident_regions.includes(intoCell), 'Entered E03 before its geometry was ready');
            crossed = true;
        }
        if (sample.focus.position[2] < releaseZ && !sample.resident_regions.includes(fromCell)) {
            retired = true;
        }
    }
    assert.ok(crossed, 'Cross from F03 into E03');
    assert.ok(retired, 'Retire F03 after passing the release distance');
}

function headingTransitions(trace) {
    const transitions = [];
    let tick = 0;
    let forward = false;
    for (const action of trace.actions) {
        if (action.type === 'tick') tick += action.count;
        if (action.type !== 'keyboard_input') continue;
        const next = action.keys.includes('KeyW');
        if (next !== forward) {
            forward = next;
            transitions.push({tick, forward});
        }
    }
    assert.deepEqual(transitions.map(entry => entry.forward), [true, false],
        'Player Playtrace must capture the actual W press and release');
    return transitions;
}

export async function runPlayer(packageRoot, root, world) {
    const image = join(packageRoot, 'game.exe');
    const tracePath = join(root, 'player-playtrace.json');
    const paths = Object.fromEntries(['appdata', 'local', 'temp', 'logs'].map(key => [key, join(root, key)]));
    await Promise.all(Object.values(paths).map(path => mkdir(path, {recursive: true})));
    const player = spawn(image, ['--record-playtrace', tracePath], {
        cwd: packageRoot, stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true,
        env: {
            ...process.env, APPDATA: paths.appdata, LOCALAPPDATA: paths.local, TEMP: paths.temp, TMP: paths.temp,
            ENGINE_LOG_DIR: paths.logs, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1'
        },
    });
    const exited = new Promise(resolve => {
        player.once('error', error => resolve({error}));
        player.once('exit', code => resolve({code}));
    });
    const lines = createInterface({input: player.stderr});
    const samples = [];
    const failures = [];
    lines.on('line', line => {
        const match = /^\[Debug\] \[world_route_replay\] (\{.*\}) \(.*\)$/.exec(line);
        if (match) samples.push(JSON.parse(match[1]));
        if (line.includes('[world_streaming]')) failures.push(line);
    });
    const failEarly = () => {
        if (failures.length > 0) throw new Error(failures.at(-1));
        if (player.exitCode !== null) throw new Error('Player exited before completing the route');
    };
    try {
        await until(() => {
            failEarly();
            return samples.length > 0;
        }, 'the Player viewport to initialize', 25_000);
        await focusWindow(player.pid, image, 'player-route-focus', 'Player');
        const start = await until(() => {
            failEarly();
            const latest = samples.at(-1);
            return latest?.focus.grounded === true && latest.resident_regions.includes(fromCell) && latest;
        }, 'the Player starting in F03', 40_000);
        const baselineIndex = samples.indexOf(start);
        await input(player.pid, image, 'player-route-down');
        try {
            await until(() => {
                failEarly();
                const latest = samples.at(-1);
                return latest.focus.position[2] < releaseZ - 4 && !latest.resident_regions.includes(fromCell);
            }, 'Player crossing F03/E03 and retiring F03', 32_000);
        } finally {
            await input(player.pid, image, 'player-route-up');
        }
        await delay(350);
        await input(player.pid, image, 'player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(8000, {timeout: true})]), {code: 0});
        const evidence = samples.slice(baselineIndex);
        verifyRoute(evidence, world);
        const trace = JSON.parse(await readFile(tracePath, 'utf8'));
        return {samples: evidence, transitions: headingTransitions(trace)};
    } finally {
        lines.close();
        if (player.exitCode === null && player.pid !== undefined) player.kill();
        await Promise.race([exited, delay(1500)]);
    }
}

async function buildPlayer(view, revision, destination) {
    await mkdir(destination);
    await view.evaluate('window.worldRouteBuild = {}; (async () => {' +
        'const build = await ' + invoke + '("editor_prepare_project_build", ' +
        JSON.stringify({expectedRevision: revision, destination}) + ');' +
        'return await ' + invoke + '("editor_finish_project_build", {buildId: build.build_id});' +
        '})().then(result => {window.worldRouteBuild.result = result;}, error => {' +
        'window.worldRouteBuild.error = String(error);}); true');
    return until(async () => {
        const status = await view.evaluate('window.worldRouteBuild');
        if (status.error) throw new Error(status.error);
        return status.result;
    }, 'Greatwood export', 85_000);
}

async function beginEditorPlay(view) {
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(invoke + '("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'a rendered Game viewport');
}

async function observeEditor(view, samples) {
    const status = await view.invoke('editor_viewport_editor_state');
    const game = status.game_status;
    const focus = status.region_streaming?.route_focus;
    if (!game || !focus || status.region_streaming.run_id !== game.run_id) return;
    const current = {...game, focus};
    if (samples.at(-1)?.focus.tick !== focus.tick) samples.push(current);
    return current;
}

async function replayEditor(view, pid, world, transitions) {
    const image = join(packageDirectory, 'game-engine-editor.exe');
    await beginEditorPlay(view);
    const samples = [];
    const first = await until(async () => {
        const sample = await observeEditor(view, samples);
        return sample?.focus.grounded === true && sample.resident_regions.includes(fromCell) && sample;
    }, 'the Editor starting in F03', 30_000);
    samples.splice(0, samples.length - 1);
    await view.send('Page.bringToFront').catch(() => undefined);
    const native = await focusWindow(pid, image, 'menu-focus', 'Editor');
    await input(pid, image, 'click', Math.round(native.width / 2), Math.round(native.height / 2));
    const focused = await observeEditor(view, samples) ?? first;
    // Let the Editor settle after acquiring focus. Schedule the recorded
    // press and release at the same relative ticks, within sampling tolerance.
    const offset = Math.max(0, focused.focus.tick + 12 - transitions[0].tick);
    let pressed = false;
    try {
        for (const event of transitions) {
            await until(async () => {
                const sample = await observeEditor(view, samples);
                return sample?.focus.tick >= event.tick + offset;
            }, 'recorded Editor input tick ' + event.tick, 32_000);
            await input(pid, image, event.forward ? 'route-down' : 'route-up');
            pressed = event.forward;
        }
        const release = samples.at(-1).focus.tick;
        await until(async () => (await observeEditor(view, samples))?.focus.tick >= release + 12,
            'the Editor release frame');
        verifyRoute(samples, world);
        return samples;
    } finally {
        if (pressed) await input(pid, image, 'route-up');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        await view.waitFor(invoke + '("editor_snapshot").then(snapshot => snapshot.mode === "edit")', 'Edit mode');
    }
}

async function missingCell(view, project, descriptor) {
    const cell = join(project, 'assets', descriptor.asset_path);
    const missing = cell + '.qa-aside';
    await rename(cell, missing);
    let restored = false;
    try {
        await beginEditorPlay(view);
        const failed = await until(async () => {
            const status = await view.invoke('editor_viewport_editor_state');
            const stream = status.region_streaming;
            const event = stream?.events.find(event => event.scene_id === intoCell && event.phase === 'failed');
            return event && {event, runId: stream.run_id};
        }, 'the missing E03 source diagnosis');
        assert.match(failed.event.error, /cell-e03.*(missing|exist|find|open|read)/i);
        await rename(missing, cell);
        restored = true;
        await view.invoke('editor_viewport_action', {
            action: {type: 'retry_world_region', run_id: failed.runId, scene_id: intoCell},
        });
        const recovered = await until(async () => {
            const status = await view.invoke('editor_viewport_editor_state');
            return status.game_status?.resident_regions.includes(intoCell) && status.game_status;
        }, 'E03 available again in the same Editor run');
        assert.equal(recovered.run_id, failed.runId);
        return failed.event;
    } finally {
        if (!restored) await rename(missing, cell);
        const snapshot = await view.invoke('editor_snapshot');
        if (snapshot.mode === 'play') await view.click('workspace-toolbar button', {label: 'Stop'});
    }
}

test('record the exported Player boundary route and replay it in Editor Play', options, () =>
    withEditor('greatwood-route', async ({view, root, project, pid}) => {
        assert.ok(isAbsolute(fixture), 'Choose an absolute Greatwood manifest');
        await cp(dirname(fixture), project, {
            recursive: true, force: false, errorOnExist: true,
            filter: path => !/\.(exe|pdb)$/i.test(path),
        });
        const manifest = join(project, 'project.json');
        const manifestBytes = await readFile(manifest);
        const authored = JSON.parse(manifestBytes);
        const world = authored.startup_scene_id;
        const from = authored.world_regions.find(region => region.world === world && region.scene === fromCell);
        const into = authored.world_regions.find(region => region.world === world && region.scene === intoCell);
        assert.equal(from.bounds.min[2], boundaryZ);
        assert.equal(into.bounds.max[2], boundaryZ);
        assert.equal(from.bounds.min[2] - from.release_distance, releaseZ);
        const report = {
            fixture, fixtureSha256: createHash('sha256').update(manifestBytes).digest('hex'),
            world, from: fromCell, into: intoCell, boundaryZ, releaseZ,
        };
        try {
            const opened = await view.invoke('editor_open_project', {
                manifestPath: manifest, expectedRevision: null, discardUnsaved: false,
            });
            await view.evaluate('location.replace("/editor"); true');
            await view.waitFor('document.querySelector("editor-workspace")', 'the Greatwood workspace');
            const result = await buildPlayer(view, opened.revision, join(root, 'exports'));
            let player;
            if (priorRecording) {
                assert.ok(isAbsolute(priorRecording), 'Choose an absolute route report path');
                const recorded = JSON.parse(await readFile(priorRecording, 'utf8'));
                assert.equal(recorded.fixtureSha256, report.fixtureSha256);
                assert.equal(recorded.world, world);
                player = recorded.player;
                assert.equal(player.transitions.length, 2);
                const [press, release] = player.transitions;
                assert.equal(press.forward, true);
                assert.equal(release.forward, false);
                assert.ok(Number.isSafeInteger(press.tick) && Number.isSafeInteger(release.tick) &&
                    press.tick >= 0 && release.tick > press.tick && release.tick - press.tick <= 1_800);
                verifyRoute(player.samples, world);
                report.priorRecording = priorRecording;
            } else {
                player = await runPlayer(result.path, join(root, 'player'), world);
            }
            report.player = player;
            report.editor = await replayEditor(view, pid, world, player.transitions);
            for (const axis of [0, 2]) {
                assert.ok(Math.abs(report.editor[0].focus.position[axis] - player.samples[0].focus.position[axis]) < 0.002,
                    'Both hosts must start at the same authored position');
            }
            report.missingCell = await missingCell(view, project, authored.scenes.find(scene => scene.id === intoCell));
            assert.deepEqual(await readFile(manifest), manifestBytes, 'Replay preserves the authored source');
        } catch (error) {
            report.failure = String(error);
            throw error;
        } finally {
            await writeFile(join(root, 'world-route-report.json'), JSON.stringify(report, null, 2) + '\n');
        }
    }, {openSample: false}));
