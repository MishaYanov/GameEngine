// Use one native Editor process for both projects and exercise each exported Player.
import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {copyFileSync, mkdirSync, readFileSync, readdirSync, renameSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {promisify} from 'node:util';
import {bin, digest, games, generate, packagedModule, state, workspace} from './fixtures.mjs';

const exec = promisify(execFile);
const dir = workspace('native');
const distribution = process.env.GAME_ENGINE_EDITOR_E2E_PACKAGE;
const pkg = distribution || join(dir, 'Editor');
const editor = join(pkg, 'game-engine-editor.exe');
const bundled = join(pkg, 'release/player/game.exe');
const destination = join(dir, 'export');
mkdirSync(destination);
if (!distribution) {
    mkdirSync(join(pkg, 'release/player'), {recursive: true});
    copyFileSync(join(bin, 'app.exe'), editor);
    copyFileSync(join(bin, 'game.exe'), bundled);
}
const hashes = {editor: digest(editor), player: digest(bundled)};
process.env.GAME_ENGINE_EDITOR_E2E_ROOT = dir;
process.env.GAME_ENGINE_EDITOR_E2E_PACKAGE = pkg;
const {withEditor, focusNativeEditor} = await import('../../apps/editor-e2e/desktop.mjs');
const {choosePlaytestFile} = await import('../../apps/editor-e2e/playtest-native-support.mjs');
const replay = process.argv.includes('--replay');
const pointer = resolve('apps/editor-e2e/native-pointer.py');

async function native(pid, exe, action, ...args) {
    const result = await exec('python', ['-B', pointer, String(pid), exe, action, ...args.map(String)],
        {timeout: action === 'foreground-probe' ? 245000 : 7000, windowsHide: true});
    return JSON.parse(result.stdout);
}

async function press(pid, exe, key) {
    if (!key) return;
    assert.ok(['W', 'S'].includes(key));
    const prefix = exe === editor ? '' : 'player-';
    const args = key === 'S' ? [1] : [];
    // Never repeat a delivered press. Reacquire only when the HWND check refused it.
    for (let attempt = 0; ; attempt++) {
        try {
            await native(pid, exe, prefix + 'route-down', ...args);
            break;
        } catch (error) {
            if (attempt >= 2 || !error.message.includes('must own foreground before sending movement')) throw error;
            if (exe === editor) await capture(pid);
            else await native(pid, exe, 'player-route-focus');
        }
    }
    try { await delay(120); }
    finally { await native(pid, exe, prefix + 'route-up', ...args); }
    await delay(250);
}

async function capture(pid) {
    const area = await native(pid, editor, 'foreground-probe');
    await native(pid, editor, 'click', Math.round(area.width / 2), Math.round(area.height / 2));
    await delay(150);
}

async function observeEditor(view, pid, steps) {
    const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    for (const [key, ...expected] of steps) {
        if (!replay) await press(pid, editor, key);
        const status = await view.waitFor(viewport + '.then(s => s.game_status?.scene_id === ' +
            JSON.stringify(expected[0]) + ' && s.game_status.gameplay?.objective === ' +
            JSON.stringify(expected[1]) + ' && s.game_status.gameplay?.detail === ' +
            JSON.stringify(expected[2]) + ' && s.game_status.gameplay.completed === ' +
            JSON.stringify(expected[4]) + ' && s.game_status)', expected.join(' '));
        const actual = state(status);
        console.log('Editor', pid, actual);
        assert.deepEqual(actual, expected);
    }
}

async function playEditor(view, pid, steps) {
    const click = label => view.click('workspace-toolbar button', {label});
    const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    await click('Play');
    await view.waitFor(viewport + '.then(s => s.settings.view === "game" && s.game_status)', 'Play');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)', 'Game draw');
    if (!replay) await focusNativeEditor(view, () => capture(pid));
    await observeEditor(view, pid, replay ? steps.slice(0, 1) : steps);
    await click('Stop');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_snapshot").then(s => s.mode === "edit" && !s.dirty)', 'clean Stop');
}

// Use the host's own playable identity and only replace the physical input records.
function route(steps) {
    const records = [];
    let scene = steps[0][1], generation = 0, tick = 0;
    for (const [key, next] of steps) {
        if (key) {
            records.push({type: 'buttons', held: [{key: key.toLowerCase()}]}, {type: 'tick', count: 1});
            tick++;
            if (scene !== next) {
                records.push({type: 'transition', scene_id: next, scene_generation: ++generation, tick});
                scene = next;
            }
            records.push({type: 'buttons', held: []});
        }
        records.push({type: 'tick', count: 90});
        tick += 90;
    }
    return records;
}

async function tool(view, label) {
    console.log(label);
    if (!await view.evaluate('document.querySelector("editor-playtest-tools > details")?.open')) {
        await view.click('editor-playtest-tools > details > summary');
    }
    await view.click('editor-playtest-tools button', {label});
}

async function replayEditor(view, pid, game) {
    const path = join(dir, game.id + '-route.json');
    const scope = await view.invoke('editor_authoring_scope');
    const status = 'window.__TAURI_INTERNALS__.invoke("editor_playtest_status", {expectedGeneration:' +
        scope.workspace_generation + '})';
    await tool(view, 'Record Next Play');
    await view.waitFor(status + '.then(s => s.recording === "armed")', 'recording armed');
    await playEditor(view, pid, game.steps);
    await tool(view, 'Export Playtest');
    await choosePlaytestFile(pid, dir, 'Export Playtest', path);
    await view.waitFor(status + '.then(s => s.recording === "idle" && s.result)', 'playtest identity');
    const trace = JSON.parse(readFileSync(path, 'utf8'));
    writeFileSync(path, JSON.stringify({...trace, records: route(game.steps)}));
    await tool(view, 'Replay Playtest');
    await choosePlaytestFile(pid, dir, 'Replay Playtest', path);
    await observeEditor(view, pid, game.steps);
    const result = await view.waitFor(status + '.then(s => !s.replaying && (s.result || s.error) && s)', 'finished replay');
    assert.equal(result.error, undefined);
    assert.equal(result.result.elapsed_ticks, 545);
    return path;
}

const exports = [];
let editorPid;
if (process.argv.includes('--checkpoint-only')) {
    // Isolate foreground-dependent save testing from deterministic replay qualification.
    const game = games.find(g => g.settings.save_id);
    const project = generate(dir, game);
    await exec(join(bin, 'compiler.exe'), ['--stage', join(project, 'project.json'), destination], {windowsHide: true});
    const path = join(destination, game.name);
    const player = join(path, 'game.exe');
    copyFileSync(bundled, player);
    assert.equal(digest(player), hashes.player);
    exports.push({game, project, player, wasm: packagedModule(path)});
} else await withEditor('games', async ({view, pid}) => {
    editorPid = pid;
    let expectedRevision = null;
    for (const game of games) {
        const project = generate(dir, game);
        const manifestPath = join(project, 'project.json');
        const inputs = readdirSync(project, {recursive: true}).filter(name => /\.(json|rs)$/i.test(name));
        const authored = () => inputs.map(name => digest(join(project, name)));
        const original = authored();
        let trace;
        for (const steps of [game.steps, game.steps.slice(0, 1)]) {
            await view.invoke('editor_open_project', {manifestPath, expectedRevision, discardUnsaved: false});
            await view.evaluate('location.replace("/editor?project=" + performance.now()); true');
            await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes(' +
                JSON.stringify(game.name) + ')', game.name);
            await view.resize(1480, 890);
            if (replay && steps === game.steps) trace = await replayEditor(view, pid, game).catch(error => {
                console.error(error);
                throw error;
            });
            else await playEditor(view, pid, steps);
            assert.deepEqual(authored(), original, 'Stop must preserve authored project and script inputs');
            expectedRevision = (await view.invoke('editor_snapshot')).revision;
        }
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision, destination});
        const {path} = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const player = join(path, 'game.exe');
        assert.equal(digest(player), hashes.player);
        assert.equal(digest(editor), hashes.editor);
        const wasm = packagedModule(path);
        console.log(JSON.stringify({name: game.name, pid, ...hashes, wasm}));
        exports.push({game, project, player, wasm, trace});
        expectedRevision = (await view.invoke('editor_snapshot')).revision;
    }
}, {openSample: false}).catch(async error => {
    if (error.message !== 'The disposable Editor did not exit' || exports.length !== games.length) throw error;
    // A busy Windows graphics driver may finish teardown after the helper's ten-second deadline.
    for (let n = 0; n < 60; n++) {
        try { process.kill(editorPid, 0); }
        catch (probe) {
            if (probe.code === 'ESRCH') {
                console.log('Confirmed late Editor exit', editorPid);
                return;
            }
            throw probe;
        }
        await delay(500);
    }
    throw error;
});

async function playExport(game, player, cwd, steps, trace) {
    const {SystemRoot, VK_LAYER_PATH} = process.env;
    const child = spawn(player, trace ? ['--replay-playtest', trace] : [], {cwd, windowsHide: !!trace, stdio: 'ignore', env: {
        SystemRoot, VK_LAYER_PATH, PATH: join(SystemRoot, 'System32'), TEMP: cwd, TMP: cwd,
        APPDATA: cwd, LOCALAPPDATA: cwd, USERPROFILE: cwd, ENGINE_LOG_DIR: join(cwd, 'logs'),
    }});
    const exited = new Promise(done => child.once('exit', done));
    try {
        if (trace) {
            const {stdout} = await exec('powershell.exe', ['-NoProfile', '-Command',
                '$p = Get-Process -Id ' + child.pid + '; $last = ""; while (!$p.HasExited) { ' +
                '$p.Refresh(); $title = $p.MainWindowTitle; if ($title -and $title -ne $last) { ' +
                '$title; $last = $title }; Start-Sleep -Milliseconds 15 }'], {windowsHide: true, timeout: 90000});
            const titles = stdout.trim().split(/\r?\n/);
            console.log('Player', child.pid, titles);
            assert.equal(await exited, 0);
            for (const [, scene, objective, detail, score, completed] of steps) {
                const expected = [game.name, objective, detail, 'Score: ' + score,
                    ...(completed ? ['Complete! F10 to restart'] : []),
                    'Replaying playtest, Esc to cancel', 'Scene: ' + scene].join(' | ');
                const index = titles.indexOf(expected);
                assert.ok(index >= 0, expected);
                titles.splice(0, index + 1);
            }
            return;
        }
        for (const [key, scene, objective, detail, score, completed] of steps) {
            await press(child.pid, player, key);
            const expected = [game.name, objective, detail, 'Score: ' + score,
                ...(completed ? ['Complete! F10 to restart'] : []), 'Scene: ' + scene].join(' | ');
            let title, focused = false;
            for (let attempt = 0; attempt < 20; attempt++) {
                assert.equal(child.exitCode, null, 'Player exited');
                const result = await exec('powershell.exe', ['-NoProfile', '-Command',
                    '(Get-Process -Id ' + child.pid + ').MainWindowTitle'], {windowsHide: true});
                title = result.stdout.trim();
                if (!key && !focused && title.startsWith(game.name + ' | ')) {
                    await native(child.pid, player, 'player-route-focus');
                    focused = true;
                }
                if (title === expected) break;
                await delay(200);
            }
            console.log('Player', child.pid, title);
            assert.equal(title, expected);
        }
        await native(child.pid, player, 'player-route-close');
        assert.equal(await Promise.race([exited, delay(8000, 'timeout', {ref: false})]), 0);
    } finally {
        if (child.exitCode === null) child.kill();
    }
}

assert.equal(new Set(exports.map(e => e.wasm)).size, process.argv.includes('--checkpoint-only') ? 1 : games.length);
for (const {project} of exports) renameSync(project, project + '-unavailable');
if (process.argv.includes('--clean-kit')) {
    assert.ok(replay && exports.length === games.length);
    const manifest = exports.map(({game, trace, wasm}) => {
        copyFileSync(trace, join(destination, game.id + '.json'));
        if (game.settings.save_id) {
            const resume = JSON.parse(readFileSync(trace, 'utf8'));
            resume.records = [{type: 'tick', count: 120}];
            writeFileSync(join(destination, game.id + '-resume.json'), JSON.stringify(resume));
        }
        const titles = game.steps.map(([, scene, objective, detail, score, completed]) =>
            [game.name, objective, detail, 'Score: ' + score, ...(completed ? ['Complete! F10 to restart'] : []),
                'Replaying playtest, Esc to cancel', 'Scene: ' + scene].join(' | '));
        return {id: game.id, name: game.name, wasm, titles, save: !!game.settings.save_id};
    });
    writeFileSync(join(destination, 'checks.json'), JSON.stringify({player: hashes.player, games: manifest}, null, 2));
    copyFileSync(join(import.meta.dirname, 'verify-clean.ps1'), join(destination, 'verify-clean.ps1'));
    console.log('Clean kit', destination);
    const result = await exec('powershell.exe', ['-NoProfile', '-File', join(destination, 'verify-clean.ps1'),
        '-IsolatedPath'], {windowsHide: true, timeout: 300000});
    console.log(result.stdout);
} else for (const {game, player, trace} of exports) {
    const cwd = join(dir, game.id + '-profile');
    mkdirSync(cwd);
    await playExport(game, player, cwd, game.steps, trace);
    if (game.settings.save_id && (!trace || process.argv.includes('--checkpoint'))) {
        if (trace) await playExport(game, player, cwd, game.steps);
        const restored = ['', ...game.steps.at(-1).slice(1)];
        await playExport(game, player, cwd, [restored]);
    }
}
