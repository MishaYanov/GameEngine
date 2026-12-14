import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, readFile, stat} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const demo = process.env.GAME_ENGINE_EDITOR_E2E_DEMO;
const options = {
    skip: process.platform === 'win32' && packageDirectory && ['0', '1'].includes(demo)
        ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE, GAME_ENGINE_EDITOR_E2E_ROOT and GAME_ENGINE_EDITOR_E2E_DEMO',
    timeout: 150_000,
};
const invoke = 'window.__TAURI_INTERNALS__.invoke';

test('The installed profile creates, plays, and exports a project using its bundled Player', options, () =>
    withEditor(demo === '1' ? 'release-demo' : 'release-standard', async ({view, root}) => {
        const demoEnabled = demo === '1';
        const sample = join(packageDirectory, 'release', 'samples', 'cinder-oath', 'project.json');
        if (demoEnabled) {
            assert.ok((await stat(sample)).isFile());
        } else {
            await assert.rejects(stat(join(packageDirectory, 'release', 'samples')), {code: 'ENOENT'});
        }

        await view.resize(1150, 770);
        const capabilities = await view.invoke('editor_capabilities');
        assert.equal(Boolean(capabilities.demo_project), demoEnabled);
        if (demoEnabled) {
            await view.waitFor('document.querySelector("#project-template option[value=cinder_oath]")', 'the demo choice');
        }
        assert.deepEqual(
            await view.evaluate('[...document.querySelector("#project-template").options].map(option => option.value)'),
            demoEnabled ? ['blank', 'first_playable', 'crossroads', 'cinder_oath'] : ['blank', 'first_playable', 'crossroads'],
        );
        assert.equal(await view.evaluate('document.querySelector("#project-template").value'), 'blank');

        if (demoEnabled) {
            await view.evaluate(`(() => {
                const select = document.querySelector('#project-template');
                select.value = 'cinder_oath';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()`);
        }
        const name = demoEnabled ? 'Demo Export Test' : 'Standard Export Test';
        await view.fill('#project-name', name);
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type="submit"]');
        await view.waitFor('document.querySelector("editor-workspace")', 'the created project');
        const manifest = JSON.parse(await readFile(join(root, name, 'project.json'), 'utf8'));
        assert.equal(manifest.gameplay_module ?? null, demoEnabled ? 'cinder_oath' : null);

        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "play")`, 'Play mode');
        await view.waitFor(`${invoke}("editor_viewport_status").then(s => s.visible && !s.error)`, 'native Game view');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "edit" && s)`, 'Stop Play');

        const destination = join(root, 'exports');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {
            expectedRevision: stopped.revision,
            destination
        });
        await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const player = join(destination, name, 'game.exe');
        const bundledPlayer = join(packageDirectory, 'release', 'player', 'game.exe');
        assert.ok((await readFile(player)).equals(await readFile(bundledPlayer)), 'export uses its bundled Player');
        const customPaths = Object.fromEntries(
            Object.entries({
                APPDATA: 'appdata',
                LOCALAPPDATA: 'local',
                TEMP: 'temp',
                TMP: 'temp',
                ENGINE_LOG_DIR: 'logs'
            })
                .map(([variable, dir]) => [variable, join(root, dir)]),
        );
        const startup = await promisify(execFile)(player, ['--smoke-test'], {
            cwd: root, env: {...process.env, ...customPaths}, timeout: 90_000, windowsHide: true,
        });
        assert.match(startup.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    }, {openSample: false}));
