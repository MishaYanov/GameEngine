// Run against a freshly packaged stock Editor and Player in an isolated E2E root.
import assert from 'node:assert/strict';
import {execFileSync} from 'node:child_process';
import {mkdirSync, readFileSync, readdirSync, renameSync} from 'node:fs';
import {join} from 'node:path';
import {withEditor} from '../../../apps/editor-e2e/desktop.mjs';
import {generate, name} from './generate.mjs';

await withEditor('lantern', async ({view, root, project}) => {
    const manifestPath = generate(project);
    const inputs = readdirSync(project, {recursive: true}).filter(file => /\.(json|rs)$/i.test(file));
    const authored = () => inputs.map(file => readFileSync(join(project, file)));
    const original = authored();
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes(' +
        JSON.stringify(name) + ')', 'Lantern Meridian workspace');
    await view.resize(1480, 890);
    await view.click('workspace-toolbar button', {label: 'Play'});
    const invoke = 'window.__TAURI_INTERNALS__.invoke';
    await view.waitFor(invoke + '("editor_viewport_editor_state").then(s => s.settings.view === "game" && ' +
        's.game_status?.gameplay?.objective === "Woodland | Gather the last ember")', 'first objective', 60000);
    await view.waitFor(invoke + '("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'first native draw');
    const scope = await view.invoke('editor_authoring_scope');
    const inspection = await view.invoke('editor_gameplay_inspect', {expectedGeneration: scope.workspace_generation});
    assert.ok(inspection.active && inspection.run_id);
    assert.ok(inspection.budget?.[0] > 0 && inspection.budget[0] <= inspection.budget[1]);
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
}, {openSample: false});
