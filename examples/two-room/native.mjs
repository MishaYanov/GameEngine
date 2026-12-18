import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {copyFile, cp, mkdir, mkdtemp, readFile, readdir, rename} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {promisify} from 'node:util';
import {project, root, route, state} from './verify.mjs';

const exec = promisify(execFile);
const dir = await mkdtemp(join(root, 'native-'));
const pkg = join(dir, 'Editor');
const editor = join(pkg, 'game-engine-editor.exe');
const source = join(dir, 'source');
const destination = join(dir, 'export');
await mkdir(join(pkg, 'release/player'), {recursive:true});
await mkdir(destination);
await cp(project, source, {recursive:true});
await copyFile(join(root, 'build/debug/app.exe'), editor);
await copyFile(join(root, 'build/debug/game.exe'), join(pkg, 'release/player/game.exe'));
process.env.GAME_ENGINE_EDITOR_E2E_ROOT = dir;
process.env.GAME_ENGINE_EDITOR_E2E_PACKAGE = pkg;
const {withEditor} = await import('../../apps/editor-e2e/desktop.mjs');
const pointer = resolve('apps/editor-e2e/native-pointer.py');

async function native(pid, exe, action, ...args) {
    const result = await exec('python', ['-B', pointer, String(pid), exe, action, ...args.map(String)],
        {timeout:7000, windowsHide:true});
    return JSON.parse(result.stdout);
}

async function press(pid, exe, key) {
    if (!key) return;
    const prefix = exe === editor ? '' : 'player-';
    const args = key === 'S' ? [1] : [];
    await native(pid, exe, prefix + 'route-down', ...args);
    try { await delay(120); }
    finally { await native(pid, exe, prefix + 'route-up', ...args); }
    await delay(250);
}

const manifest = join(source, 'project.json');
const authored = () => Promise.all([manifest, join(source, 'assets/scenes/studio.json'),
    join(source, 'assets/scenes/hall.json')].map(path => readFile(path)));
const original = await authored();
let installation;
await withEditor('rooms', async ({view, pid}) => {
    const click = label => view.click('workspace-toolbar button', {label});
    const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
    const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    let expectedRevision = null;
    for (const steps of [route, route.slice(0, 1)]) {
        await view.invoke('editor_open_project', {manifestPath:manifest, expectedRevision, discardUnsaved:false});
        await view.evaluate('location.replace("/editor?rooms=" + performance.now()); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Paint Rooms")', 'project');
        await view.resize(1480, 890);
        await click('Play');
        await view.waitFor(viewport + '.then(s => s.settings.view === "game" && s.game_status)', 'Play');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)', 'Game draw');
        await view.send('Page.bringToFront');
        const area = await native(pid, editor, 'menu-focus');
        await native(pid, editor, 'click', Math.round(area.width/2), Math.round(area.height/2));
        await delay(250);
        for (const [key, ...expected] of steps) {
            await press(pid, editor, key);
            const status = await view.waitFor(viewport + '.then(s => s.game_status?.scene_id === ' +
                JSON.stringify(expected[0]) + ' && s.game_status.gameplay?.objective === ' +
                JSON.stringify(expected[1]) + ' && s.game_status.gameplay?.detail === ' +
                JSON.stringify(expected[2]) + ' && s.game_status)', expected.join(' '));
            const actual = state(status);
            console.log('Editor', actual);
            assert.deepEqual(actual, expected);
        }
        await click('Stop');
        await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'clean Stop');
        assert.deepEqual(await authored(), original);
        expectedRevision = (await view.invoke('editor_snapshot')).revision;
    }
    const build = await view.invoke('editor_prepare_project_build', {expectedRevision, destination});
    installation = (await view.invoke('editor_finish_project_build', {buildId:build.build_id})).path;
}, {openSample:false});

await rename(source, join(dir, 'unavailable'));
const player = join(installation, 'game.exe');
assert.deepEqual(await readFile(player), await readFile(join(pkg, 'release/player/game.exe')));
const files = await readdir(installation, {recursive:true});
assert.ok(!files.some(name => /\.(rs|toml|py|mjs)$/i.test(name)));
const cwd = join(dir, 'isolated');
await mkdir(cwd);
const {SystemRoot, VK_LAYER_PATH} = process.env;
const child = spawn(player, [], {cwd, windowsHide:true, stdio:'ignore', env:{
    SystemRoot, VK_LAYER_PATH, PATH:join(SystemRoot, 'System32'), TEMP:cwd, TMP:cwd,
    APPDATA:cwd, LOCALAPPDATA:cwd, USERPROFILE:cwd, ENGINE_LOG_DIR:join(cwd,'logs'),
}});
const exited = new Promise(done => child.once('exit', done));
try {
    for (const [key, scene, paint, detail, score, completed] of route) {
        await press(child.pid, player, key);
        const expected = ['Paint Rooms', paint, detail, 'Score: ' + score,
            ...(completed ? ['Complete! F10 to restart'] : []), 'Scene: ' + scene].join(' | ');
        let title;
        for (let attempt = 0; attempt < 20; attempt++) {
            assert.equal(child.exitCode, null, 'Player exited');
            const result = await exec('powershell.exe', ['-NoProfile', '-Command',
                '(Get-Process -Id ' + child.pid + ').MainWindowTitle'], {windowsHide:true});
            title = result.stdout.trim();
            if (title === expected) break;
            await delay(200);
        }
        console.log('Player', title);
        assert.equal(title, expected);
        if (!key) await native(child.pid, player, 'player-route-focus');
    }
    await native(child.pid, player, 'player-route-close');
    assert.equal(await Promise.race([exited, delay(8000, 'timeout', {ref:false})]), 0);
} finally {
    if (child.exitCode === null) child.kill();
}
