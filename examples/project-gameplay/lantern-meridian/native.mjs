// Run against a freshly packaged stock Editor and Player in an isolated E2E root.
import {choosePlaytestFile} from '../../../apps/editor-e2e/playtest-native-support.mjs';
import {setTimeout as delay} from 'node:timers/promises';
import {journey} from './route.mjs';
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdirSync, readFileSync, readdirSync, renameSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {withEditor} from '../../../apps/editor-e2e/desktop.mjs';
import {generate, name} from './generate.mjs';

await withEditor('lantern', async ({view, root, project, pid}) => {
    const manifestPath = generate(project);
    const inputs = readdirSync(project, {recursive: true}).filter(file => /\.(json|rs)$/i.test(file));
    const authored = () => inputs.map(file => readFileSync(join(project, file)));
    const original = authored();
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes(' +
        JSON.stringify(name) + ')', 'Lantern Meridian workspace');
    await view.resize(1480, 890);
    await view.click('button[aria-label="Game Builder"]');
    await view.click('editor-game-builder .pages button', {label: 'Gameplay'});
    await view.waitFor(`document.querySelector('editor-project-gameplay-settings')?.innerText.includes('Checkpoint compatibility')`,
        'gameplay authoring controls');
    const settings = 'editor-project-gameplay-settings';
    assert.ok(await view.evaluate(`document.querySelector('${settings} input[type="range"]') !== null`));
    await view.click('workspace-toolbar button', {label: 'Play'});
    const invoke = 'window.__TAURI_INTERNALS__.invoke';
    await view.waitFor(invoke + '("editor_viewport_editor_state").then(s => s.settings.view === "game" && ' +
        's.game_status?.gameplay?.objective === "Woodland | Gather the last ember")', 'first objective', 60000);
    await view.waitFor(invoke + '("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'first native draw');
    const scope = await view.invoke('editor_authoring_scope');
    const inspection = await view.invoke('editor_gameplay_inspect', {expectedGeneration: scope.workspace_generation});
    assert.ok(inspection.active && inspection.run_id);
    assert.ok(inspection.ray?.distance > 0 && inspection.ray.end.length === 3);
    assert.ok(inspection.budget?.[0] > 0 && inspection.budget[0] <= inspection.budget[1]);
    await view.click('workspace-toolbar button[aria-label="Pause"]');
    await view.waitFor(invoke + '("editor_snapshot").then(s => s.paused)', 'pause');
    const paused = await view.invoke('editor_snapshot');
    await view.click('workspace-toolbar button[aria-label="Step one tick"]');
    await view.waitFor(invoke + '("editor_snapshot").then(s => s.paused && s.revision > ' + paused.revision + ')',
        'step in paused Play');
    await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
    await view.waitFor(invoke + '("editor_viewport_editor_state").then(s => s.settings.view === "scene")',
        'paused Scene view');
    const options = 'editor-viewport-toolbar button.options-toggle';
    await view.click(options);
    await view.click('#scene-viewport-options button', {label: 'Colliders'});
    await view.waitFor(invoke + '("editor_viewport_editor_state").then(s => s.settings.colliders)',
        'character, targeting and held grip diagnostics');
    await view.click(options);
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(invoke + '("editor_snapshot").then(s => s.mode === "edit" && !s.dirty)', 'clean Stop');
    assert.deepEqual(authored(), original);
    const destination = join(root, 'exports');
    mkdirSync(destination);
    const expectedRevision = (await view.invoke('editor_snapshot')).revision;
    const build = await view.invoke('editor_prepare_project_build', {expectedRevision, destination});
    const {path} = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    assert.ok(!readdirSync(path, {recursive: true}).some(file => file.endsWith('.rs')));
    renameSync(project, project + '-offline');
    const result = execFileSync(join(path, 'game.exe'), ['--smoke-test'], {
        cwd: path, windowsHide: true, timeout: 90000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
        env: {...process.env, APPDATA: join(root, 'appdata'), LOCALAPPDATA: join(root, 'local'),
            ENGINE_LOG_DIR: join(root, 'logs')},
    });
    assert.match(result, /GAME_STARTUP_SMOKE_OK mode=player/);
    console.log('Native Play, script budget, clean Stop, export and source-offline Player passed.');
    if (!process.argv[2]) return;
    const {report, trace} = checkRoute(root, path, process.argv[2]);
    renameSync(project + '-offline', project);
    const launch = view.invoke('editor_playtest_open_replay', {
        expectedGeneration: scope.workspace_generation, expectedRevision,
    });
    await Promise.all([launch, choosePlaytestFile(pid, root, 'Replay Playtest', trace)]);
    const deadline = performance.now() + 90000;
    while (performance.now() < deadline) {
        const status = await view.invoke('editor_playtest_status', {expectedGeneration: scope.workspace_generation});
        if (status.error) throw new Error(status.error);
        if (!status.replaying && status.result) {
            assert.deepEqual(status.result.scenes, report.scenes);
            assert.equal(status.result.elapsed_ticks, report.elapsed_ticks);
            assert.deepEqual(authored(), original);
            console.log('Editor replay matched the exported Player and left authored files unchanged.');
            return;
        }
        await delay(150);
    }
    throw new Error('Native editor replay timed out.');
}, {openSample: false});

function checkRoute(root, path, tools) {
    const {actions, expected} = journey();
    const source = join(root, 'route.json');
    const trace = join(root, 'playtest.json');
    writeFileSync(source, JSON.stringify({schema_version: 7, actions}));
    const output = JSON.parse(execFileSync(join(tools, 'engine-headless.exe'), [
        '--project', join(path, 'project.json'), '--replay', source, '--playtest-output', trace,
    ]));
    assert.deepEqual(output.markers.map(m => [m.label, m.scene_id, m.score, m.completed]), expected);
    const profile = join(root, 'replay-profile');
    mkdirSync(profile);
    const play = file => {
        let stdout;
        try {
            stdout = execFileSync(join(path, 'game.exe'), ['--replay-playtest', file, '--playtest-checkpoints'], {
                cwd: profile, windowsHide: true, timeout: 90000, encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'],
                env: {...process.env, APPDATA: profile, LOCALAPPDATA: profile, USERPROFILE: profile,
                    ENGINE_LOG_DIR: join(root, 'logs')},
            });
        } catch (error) {
            throw new Error(error.stderr?.slice(-1200) || error.message);
        }
        return JSON.parse(stdout.trim().split('\n').find(line => line.includes('"elapsed_ticks"')));
    };
    const start = performance.now();
    const report = play(trace);
    console.log('Player replay including process launch took', Math.round(performance.now() - start), 'ms.');
    assert.equal(report.end, 'complete');
    assert.deepEqual(report.scenes.map(s => s.scene_id),
        ['woodland', 'workshop', 'workshop', 'observatory', 'workshop', 'observatory', 'workshop', 'woodland', 'workshop', 'observatory']);
    const slots = readdirSync(profile, {recursive: true}).filter(p => p.includes('PlaytestCheckpoints') && p.endsWith('.json'));
    assert.equal(slots.length, 1);
    const slot = join(profile, slots[0]);
    const saved = readFileSync(slot, 'utf8');
    const checkpoint = JSON.parse(saved);
    assert.equal(checkpoint.scene, 'observatory');
    assert.equal(checkpoint.values.dawn, 1);
    assert.deepEqual(checkpoint.variables.bag.items, [101, 202]);
    assert.ok(checkpoint.variables.focus_point.position[0] > .85);
    assert.ok(!('events' in checkpoint));
    const resume = JSON.parse(readFileSync(trace));
    resume.identity.entry_scene_id = checkpoint.scene;
    resume.identity.entry_scene_path = 'scenes/observatory.json';
    resume.records = [{type: 'tick', count: 60}];
    const cold = join(root, 'cold.json');
    writeFileSync(cold, JSON.stringify(resume));
    assert.equal(play(cold).elapsed_ticks, 60);
    assert.equal(readFileSync(slot, 'utf8'), saved);
    console.log('Exported Player completed', report.elapsed_ticks, 'ticks, revisits and cold checkpoint reload.');
    return {report, trace};
}
