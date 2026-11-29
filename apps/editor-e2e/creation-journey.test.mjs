import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const options = {
    skip: process.platform === 'win32' && packageDirectory
        ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 150_000,
};
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const gate = 's.document.entities.find(e => e.key === "gate")';

test('First Playable turns an Agent edit into a tested, exportable game', options, () =>
    withEditor('first-playable', async ({view, root}) => {
        const durations = {};
        const record = async (label, action) => {
            const started = performance.now();
            const result = await action();
            durations[label] = Math.round(performance.now() - started);
            return result;
        };
        await view.resize(1440, 900);
        await view.evaluate(`(function () {
            const select = document.querySelector('#project-template');
            select.value = 'first_playable';
            select.dispatchEvent(new Event('change', {bubbles: true}));
            return select.value;
        })()`).then(template => assert.equal(template, 'first_playable'));
        await view.fill('#project-name', 'First Playable QA');
        await view.fill('#destination', root);
        await record('new_project_to_scene_ms', async () => {
            await view.click('app-project-setup button[type=submit]');
            await view.waitFor(snapshot + '.then(s => s.project.name === "First Playable QA")', 'the starter workspace');
        });

        // Show the same gate in the Inspector and the Agent.
        await view.click('editor-first-playable summary');
        await record('select_gate_ms', async () => {
            await view.click('editor-first-playable button', {label: 'Inspect Gate'});
            await view.waitFor(snapshot + '.then(s => s.selection.includes("gate"))', 'Gate selection');
        });
        await view.click('.workspace-primary button.ask-action');
        const composer = 'editor-agent-drawer #agent-question';
        await view.waitFor('document.querySelector(' + JSON.stringify(composer) + ')', 'the Agent composer');

        const original = await view.invoke('editor_snapshot');
        await view.fill(composer, 'Rename this to Watch Gate');
        await record('proposal_preview_ms', async () => {
            await view.click('editor-agent-conversation button', {label: 'Draft Edit'});
            await view.waitFor('document.querySelector("[aria-label=\\"Proposed scene changes\\"]")?.textContent.includes("Watch Gate")',
                'before and after values');
        });
        const preview = await view.invoke('editor_snapshot');
        assert.equal(preview.revision, original.revision);
        assert.equal(preview.document.entities.find(entity => entity.key === 'gate').name, 'Gate');

        await record('agent_apply_ms', async () => {
            await view.click('editor-agent-change-review button', {label: 'Apply Changes'});
            await view.waitFor(snapshot + '.then(s => ' + gate + '.name === "Watch Gate")', 'the reviewed rename');
        });
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => ' + gate + '.name === "Gate")', 'one Undo restores Gate');

        for (const [width, height] of [[1080, 720], [760, 650], [1440, 900]]) {
            await view.resize(width, height);
            await view.waitFor('document.querySelector(".workspace-primary .ask-action").getClientRects().length > 0',
                'primary actions at the requested size');
        }

        await record('play_to_present_ms', async () => {
            await view.click('workspace-toolbar button', {label: 'Play'});
            await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'Play mode');
            await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
                'native Game rendering');
        });
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Edit mode');
        const destination = join(root, 'exports');
        await mkdir(destination);
        await record('export_ms', async () => {
            const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
            await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        });
        const exportFolder = join(destination, 'First Playable QA');
        const manifest = JSON.parse(await readFile(join(exportFolder, 'project.json'), 'utf8'));
        assert.equal(manifest.gameplay_module ?? null, null);
        assert.ok(manifest.game_hud);
        const paths = Object.fromEntries(
            Object.entries({APPDATA: 'appdata', LOCALAPPDATA: 'local', TEMP: 'temp', TMP: 'temp', ENGINE_LOG_DIR: 'logs'})
                .map(([environment, dir]) => [environment, join(root, dir)]),
        );
        const standalone = await promisify(execFile)(join(exportFolder, 'game.exe'), ['--smoke-test'], {
            cwd: root, timeout: 90_000, windowsHide: true, env: {...process.env, ...paths},
        });
        assert.match(standalone.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
        await writeFile(join(root, 'journey-timings.json'), JSON.stringify(durations, null, 2) + '\n');
    }, {openSample: false}));
