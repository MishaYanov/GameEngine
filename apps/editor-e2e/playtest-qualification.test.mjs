import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, mkdtemp, readFile, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {choosePlaytestFile as chooseFile, installedPlaytest} from './playtest-native-support.mjs';
import {checkpointOrder, destination, entry, projectName, revisedCheckpointOrder, writePlaytestFixture} from './playtest-qualification-fixture.mjs';

const qaRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const exec = promisify(execFile);
const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
const pointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const tools = 'editor-playtest-tools';
const comparison = `${tools} section[aria-label="Playtest comparison"]`;
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';

test('A recorded two-scene Playtest replays in Editor and Player and compares an authored revision', {
    skip: process.platform !== 'win32' || !packageDirectory || !qaRoot ? 'Set the packaged Windows Editor and QA output root' : false,
    timeout: 180_000,
}, async () => {
    assert.ok(isAbsolute(qaRoot));
    await mkdir(qaRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(qaRoot), 'portable-playtest-'));
    const source = join(evidence, 'source');
    const baselineManifest = await writePlaytestFixture(source);
    const revisedManifest = await writePlaytestFixture(join(evidence, 'revised-source'), true);
    const baselinePath = join(evidence, 'baseline.json');
    const revisedPath = join(evidence, 'revised.json');
    const malformedPath = join(evidence, 'malformed.json');
    await writeFile(malformedPath, '{"schema_version":1,"records":[{"type":"script"}]}');
    const packagePath = join(evidence, 'export');
    await mkdir(packagePath);
    let baseline, revised, editorReplay, installation;
    await withEditor('portable-playtest', async ({view, pid}) => {
        await openProject(view, baselineManifest, null);
        await view.resize(1480, 890);
        baseline = await recordRoute(view, pid, evidence, baselinePath, checkpointOrder);
        await selectReplay(view, pid, evidence, malformedPath);
        await view.waitFor(`document.querySelector('${tools} [role="alert"]')?.innerText`, 'malformed trace is refused');
        assert.equal((await view.invoke('editor_snapshot')).mode, 'edit');

        await selectReplay(view, pid, evidence, baselinePath);
        const nativeScope = await view.invoke('editor_authoring_scope');
        const replay = await view.waitFor(playtestStatus(nativeScope.workspace_generation) + '.then(s => s.replaying && s)', 'baseline replay owns the live viewport');
        assert.equal(replay.recording, 'idle');
        const terminal = await view.waitFor(playtestStatus(nativeScope.workspace_generation) +
            '.then(s => !s.replaying && (s.result || s.error) && s)', 'finished Editor replay');
        assert.equal(terminal.error, undefined, terminal.error);
        editorReplay = terminal.result;
        assert.deepEqual(editorReplay, baseline.summary);
        assert.equal((await view.invoke('editor_snapshot')).mode, 'edit');
        const saved = await view.invoke('editor_snapshot');
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: saved.revision, destination: packagePath});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});

        await openProject(view, revisedManifest, saved.revision);
        await openTools(view);
        await selectReplay(view, pid, evidence, baselinePath);
        await view.waitFor(`document.querySelector('${tools} [role="alert"]')?.innerText.includes('fixed rate changed')`, 'mismatched playable identity is refused');
        assert.equal((await view.invoke('editor_snapshot')).mode, 'edit');
        revised = await recordRoute(view, pid, evidence, revisedPath, revisedCheckpointOrder);
        assert.notEqual(revised.summary.identity.playable_fingerprint, baseline.summary.identity.playable_fingerprint);
        await view.click(`${tools} button`, {label: 'Compare Playtests'});
        await chooseFile(pid, evidence, 'Select Baseline Playtest', baselinePath);
        await chooseFile(pid, evidence, 'Select Revised Playtest', revisedPath);
        await view.waitFor(`document.querySelector('${comparison}')?.innerText.includes('Checkpoint order differs')`, 'route comparison');
        const result = await view.evaluate(`document.querySelector('${comparison}')?.innerText`);
        assert.match(result, /Playable identities differ/);
        assert.match(result, /Elapsed change.*Idle change/);
    }, {openSample: false});

    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));
    const {summary: player} = await installedPlaytest(installation.path, baselinePath, evidence);
    assert.deepEqual(player, baseline.summary, 'The independent installed Player reproduces checkpoint order, time, and positions');
    await writeFile(join(evidence, 'portable-playtest-report.json'), JSON.stringify({baseline, revised, editorReplay, player}, null, 2) + '\n');
    console.log(`Portable Playtest qualification evidence: ${evidence}`);
});

async function openProject(view, manifest, expectedRevision) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision, discardUnsaved: false});
    await view.evaluate('location.replace("/editor?playtest=" + performance.now()); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`, 'route workspace');
}

async function openTools(view) {
    if (!await view.evaluate(`document.querySelector('${tools} > details')?.open`)) {
        await view.click(`${tools} > details > summary`);
    }
}

async function recordRoute(view, pid, root, path, checkpointNames) {
    await openTools(view);
    await view.click(`${tools} button`, {label: 'Record Next Play'});
    await view.waitFor(`document.querySelector('${tools}')?.innerText.includes('Recording is armed.')`, 'armed recording');
    await view.click('workspace-toolbar button', {label: 'Play'});
    const started = await view.waitFor(viewport + `.then(s => s.settings.view === 'game' && s.game_status?.scene_id === ${JSON.stringify(entry)} && s)`, 'entry scene running');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)', 'a rendered Game viewport');
    await view.send('Page.bringToFront').catch(() => undefined);
    const aperture = await editorWindow(pid, 'menu-focus');
    await editorWindow(pid, 'click', Math.round(aperture.width / 2), Math.round(aperture.height / 2));
    await delay(250);
    await editorWindow(pid, 'route-down');
    try {
        await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(started.game_status.run_id)} &&
            s.game_status.scene_generation === 1 && s.game_status.scene_id === ${JSON.stringify(destination)})`, 'the authored gate commits the arrival scene');
    } finally {
        await editorWindow(pid, 'route-up');
    }
    await delay(400);
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'authored scene restored after recording');
    await openTools(view);
    await view.click(`${tools} button`, {label: 'Export Playtest'});
    await chooseFile(pid, root, 'Export Playtest', path);
    const scope = await view.invoke('editor_authoring_scope');
    const summary = await view.waitFor(playtestStatus(scope.workspace_generation) + '.then(s => s.recording === "idle" && s.result)', 'recorded route exported');
    const bytes = await readFile(path);
    const trace = JSON.parse(bytes);
    assert.equal(trace.schema_version, 1);
    assert.equal(trace.identity.entry_scene_id, entry);
    assert.match(trace.identity.playable_fingerprint, /^[a-f0-9]{64}$/);
    assert.ok(bytes.length < 1024 * 1024 && trace.records.length < 4096);
    assert.ok(trace.records.some(record => record.type === 'buttons' && record.held.length));
    assert.deepEqual(trace.records.filter(record => record.type === 'checkpoint').map(record => record.name), checkpointNames);
    assert.deepEqual(summary.checkpoints.map(checkpoint => checkpoint.name), checkpointNames);
    assert.deepEqual(summary.scenes.map(scene => scene.scene_id), [entry, destination]);
    assert.ok(summary.elapsed_ticks > 30 && summary.position_samples >= 5);
    return {summary, traceFile: path, bytes: bytes.length, recordCount: trace.records.length};
}

async function selectReplay(view, pid, evidence, source) {
    await view.click(`${tools} button`, {label: 'Replay Playtest'});
    await chooseFile(pid, evidence, 'Replay Playtest', source);
}

function playtestStatus(generation) {
    return `window.__TAURI_INTERNALS__.invoke('editor_playtest_status', {expectedGeneration:${generation}})`;
}

async function editorWindow(pid, action, ...coordinates) {
    const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const {stdout} = await exec(python, ['-B', pointer, String(pid), image, action, ...coordinates.map(String)], {timeout: 7000, windowsHide: true});
    const target = JSON.parse(stdout);
    assert.equal(target.pid, pid);
    return target;
}

