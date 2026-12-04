import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const status = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const gameMenu = 'button[popovertarget="editor-game-menu"]';
const desktop = process.platform === 'win32' && !!packageDirectory;

async function native(pid, action, ...coordinates) {
    const {stdout} = await promisify(execFile)(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'),
        action, ...coordinates.map(String),
    ], {timeout: 5000, windowsHide: true});
    return JSON.parse(stdout);
}

async function waitForRegion(pid, points, clipped) {
    const deadline = Date.now() + 5000;
    let info;
    do {
        info = await native(pid, 'region-info', ...points);
        if (info.clip.clipped === clipped) return info;
        await delay(100);
    } while (Date.now() < deadline);
    assert.equal(info.clip.clipped, clipped, 'the Win32 child receives its new clipping region');
    return info;
}

test('Dropdowns keep the native scene visible and preserve modal and click behavior', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, () => withEditor('viewport-popovers', async ({pid, view}) => {
    await view.resize(1320, 840);
    await view.waitFor(status + '.then(s => s.visible && !s.error && s.draw_calls > 0)', 'Vulkan rendering');
    const before = await view.invoke('editor_snapshot');

    // Force overlap even at window widths where the hierarchy puts the default menu clear of the Scene.
    await view.evaluate('(() => {' +
        ' const surface = document.querySelector("scene-viewport .surface").getBoundingClientRect();' +
        ' const menu = document.querySelector("#editor-game-menu");' +
        ' menu.style.left = (surface.left + 16) + "px"; menu.style.top = (surface.top + 16) + "px";' +
        ' return true; })()');
    await view.click(gameMenu);
    await view.waitFor('!!document.querySelector("#editor-game-menu:popover-open")', 'Game dropdown');
    const geometry = await view.evaluate('(() => {' +
        ' const surface = document.querySelector("scene-viewport .surface").getBoundingClientRect();' +
        ' const menu = document.querySelector("#editor-game-menu").getBoundingClientRect();' +
        ' return {width: surface.width, height: surface.height,' +
        ' inside: [menu.left - surface.left + 12, menu.top - surface.top + 12]}; })()');
    const {width, height} = await native(pid, 'info');
    const [insideX, insideY] = geometry.inside.map((position, axis) =>
        Math.round(position * (axis === 0 ? width / geometry.width : height / geometry.height)));
    const outsideX = width - 12;
    const outsideY = height - 12;
    const points = [insideX, insideY, outsideX, outsideY];
    const info = await waitForRegion(pid, points, true);
    assert.equal(info.viewport_visible, true);
    assert.deepEqual(info.clip.points_visible, [false, true]);
    assert.equal((await view.invoke('editor_viewport_status')).visible, true);

    await native(pid, 'click', outsideX, outsideY);
    await view.waitFor('!document.querySelector("#editor-game-menu:popover-open")', 'native outside click dismisses the menu');
    assert.deepEqual((await waitForRegion(pid, points, false)).clip.points_visible, [true, true]);
    assert.deepEqual((await view.invoke('editor_snapshot')).selection, before.selection);

    await view.click(gameMenu);
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.waitFor(status + '.then(s => !s.visible && !!document.querySelector("dialog:modal"))', 'modal suppresses the viewport');
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
    await view.waitFor(status + '.then(s => s.visible && !document.querySelector("dialog:modal"))', 'modal close restores the viewport');
    assert.deepEqual((await waitForRegion(pid, points, false)).clip.points_visible, [true, true]);

    await view.click('button.objects-trigger');
    await view.waitFor(status + '.then(s => s.visible && !!document.querySelector(".menu-layer:popover-open .menu-panel"))',
        'Objects dropdown stays above the visible viewport');
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
    await view.waitFor('!document.querySelector(".menu-layer:popover-open")', 'Objects dropdown dismissed');

    await view.click('button[aria-controls="scene-viewport-options"]');
    const select = '#scene-viewport-options select:has(option[value="orthographic"])';
    await view.click(select);
    await view.waitFor('!!document.querySelector(' + JSON.stringify(select + ':open') + ')',
        'the native Projection select is open');
    assert.equal((await view.invoke('editor_viewport_status')).visible, true);
    assert.equal((await native(pid, 'region-info', ...points)).clip.clipped, false);
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
}));

test('Play advances through the Cinder Oath intro with the Layout popover open', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 60_000,
}, () => withEditor('play-with-layout-popover', async ({view}) => {
    await view.resize(1280, 840);
    const game = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(state => state.game_status)';
    const menuOpen = '!!document.querySelector("#editor-workspace-docks:popover-open")';
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(game + '.then(game => game?.scene_id === "intro" && !game.paused)', 'the running intro');
    await view.click('button[popovertarget="editor-workspace-docks"]');
    await view.waitFor(menuOpen, 'the open Layout popover');
    assert.equal((await view.invoke('editor_viewport_editor_state')).game_status.scene_id, 'intro');
    await view.waitFor(game + '.then(game => game?.scene_id === "arena" && !game.paused && ' + menuOpen + ')',
        'the timed transition to the arena while Layout remains open');
}));
