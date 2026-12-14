import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {writeEnvironmentAcousticsFixture} from './environment-acoustics-fixture.mjs';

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

async function waitForRegion(pid, points, visible) {
    const deadline = Date.now() + 5000;
    let info;
    do {
        info = await native(pid, 'region-info', ...points);
        if (info.clip.points_visible[0] === visible && info.clip.points_visible[1]) return info;
        await delay(100);
    } while (Date.now() < deadline);
    assert.deepEqual(info.clip.points_visible, [visible, true], 'the Win32 child receives its new clipping region');
    return info;
}

async function gesture(view, selector, dx = 0, dy = 0) {
    // The centre of a projected cube tile is inside its parallelogram, including oblique faces.
    const point = await view.waitFor(`(() => {
        const r = document.querySelector(${JSON.stringify(selector)})?.getBoundingClientRect();
        return r?.width && {x: r.x + r.width / 2, y: r.y + r.height / 2};
    })()`, selector);
    const end = {x: point.x + dx, y: point.y + dy};
    await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...point});
    await view.send('Input.dispatchMouseEvent', {
        type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...point,
    });
    if (dx || dy) await view.send('Input.dispatchMouseEvent', {
        type: 'mouseMoved', button: 'left', buttons: 1, ...end,
    });
    await view.send('Input.dispatchMouseEvent', {type: 'mouseReleased', button: 'left', clickCount: 1, ...end});
}

test('Particle Designer keeps the Scene geometry and native viewport stable during preview', {
    skip: !desktop, timeout: 100_000,
}, () => withEditor('particle-preview-layout', async ({pid, view, root}) => {
    const manifestPath = await writeEnvironmentAcousticsFixture(join(root, 'particle-project'));
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.resize(1680, 960);
    await view.waitFor(status + '.then(s => s.visible && s.draw_calls > 0)', 'the native Scene');
    const {revision} = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {request: {expected_revision: revision,
        command: {type: 'select', keys: ['rain']}}});
    const geometry = `(() => {
        const bounds = selector => document.querySelector(selector).getBoundingClientRect().toJSON();
        return ['scene-viewport .surface', 'scene-entities-panel app-drawer', '.workspace-authoring-drawer'].map(bounds);
    })()`;
    const before = await view.evaluate(geometry);
    assert.ok(before.every(panel => panel.width > 0));
    await view.click('editor-scene-component-inspector button, editor-component-editor button', {label: 'Edit Particles…'});
    const dialog = 'editor-particle-designer dialog[open]';
    const overlay = await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.getBoundingClientRect().toJSON()`,
        'Particle Designer modal');
    const viewport = before[0];
    const {width, height} = await native(pid, 'info');
    const intersection = [(Math.max(viewport.left, overlay.left) + Math.min(viewport.right, overlay.right)) / 2,
        (Math.max(viewport.top, overlay.top) + Math.min(viewport.bottom, overlay.bottom)) / 2];
    const outside = viewport.left + 8 < overlay.left ? viewport.left + 8 : viewport.right - 8;
    assert.ok(outside < overlay.left || outside > overlay.right);
    const points = [Math.round((intersection[0] - viewport.left) * width / viewport.width),
        Math.round((intersection[1] - viewport.top) * height / viewport.height),
        Math.round((outside - viewport.left) * width / viewport.width), Math.round(height / 2)];
    const clipped = await waitForRegion(pid, points, false);
    assert.equal(clipped.viewport_visible, true);
    for (const action of ['Pause', 'Play', 'Restart']) {
        await view.click(dialog + ' .preview button', {label: action});
        assert.deepEqual(await view.evaluate(geometry), before);
        assert.equal((await view.invoke('editor_viewport_status')).visible, true);
    }
    const leftEdge = Math.max(viewport.left, overlay.left) + 12;
    const oldEdge = [Math.round((leftEdge - viewport.left) * width / viewport.width), points[1], ...points.slice(2)];
    await waitForRegion(pid, oldEdge, false);
    await gesture(view, dialog + ' .drag-handle', 95, 0);
    await view.waitFor(`document.querySelector(${JSON.stringify(dialog)})?.getBoundingClientRect().left > ${overlay.left + 50}`,
        'the moved Particle Designer');
    await waitForRegion(pid, oldEdge, true);
    assert.deepEqual(await view.evaluate(geometry), before);
    await native(pid, 'click', points[2], points[3]);
    assert.deepEqual((await view.invoke('editor_snapshot')).selection, ['rain']);
    await view.click(dialog + ' button', {label: 'Close'});
    await view.waitFor(`!document.querySelector(${JSON.stringify(dialog)})`, 'a closed Particle Designer');
    assert.equal((await waitForRegion(pid, points, true)).viewport_visible, true);
    assert.deepEqual(await view.evaluate(geometry), before);
}, {openSample: false}));

test('Floating Scene tools clip only their footprints, steer the native camera and restore placement', {
    skip: !desktop, timeout: 100_000,
}, () => withEditor('viewport-tools', async ({pid, view, root}) => {
    await view.resize(1440, 900);
    await view.fill('#project-name', 'Viewport verification');
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type="submit"]');
    await view.waitFor(status + '.then(s => s.visible && s.draw_calls > 0)', 'Vulkan rendering');
    const cube = 'editor-tool-palette[group="cube"][data-viewport-tool]';
    const panel = `document.querySelector('${cube}')`;
    const camera = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    await view.waitFor(panel + '?.querySelector(".grip") != null', 'floating cube');
    const {width, height} = await native(pid, 'info');
    const position = `(() => {
        const s = document.querySelector('scene-viewport .surface').getBoundingClientRect();
        const r = ${panel}?.getBoundingClientRect();
        return r && [Math.round((r.x + r.width / 2 - s.x) * ${width} / s.width),
            Math.round((r.y + r.height / 2 - s.y) * ${height} / s.height)];
    })()`;
    const original = await view.evaluate(position);
    const outside = [Math.floor(width / 2), height - 20];
    await waitForRegion(pid, [...original, ...outside], false);
    await view.capture(join(root, 'viewport-tools.png'));
    for (const vector of [[0, 0, 1], [1, 0, 1], [1, 1, 1]]) {
        await gesture(view, cube + ' g[data-axis="2"] [data-direction="' + vector + '"]');
        const unit = vector.map(v => v / Math.hypot(...vector));
        await view.waitFor(camera + `.then(s => {
            const d = s.camera_position.map((v, i) => v - s.camera_target[i]);
            return s.settings.projection === 'orthographic' &&
                d.every((v, i) => Math.abs(v / Math.hypot(...d) - ${JSON.stringify(unit)}[i]) < .001);
        })`, 'align to ' + vector);
    }
    const before = await view.invoke('editor_viewport_editor_state');
    await gesture(view, cube + ' .cube', -45, 15);
    await view.waitFor(camera + '.then(s => Math.abs(s.camera_position[0] - ' +
        before.camera_position[0] + ') > .001)', 'cube orbit');
    assert.deepEqual((await view.invoke('editor_viewport_editor_state')).camera_target, before.camera_target);

    await gesture(view, cube + ' .grip', -50, 175);
    const moved = await view.waitFor(position + `?.[1] > ${original[1]} + 80 && ${position}`, 'moved cube');
    await waitForRegion(pid, [...moved, ...original], false);
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_layout_preferences_load").then(p => ' +
        'JSON.stringify(p).includes("editor.viewport-tools"))', 'saved placement');
    await view.evaluate('location.reload(); true');
    await view.waitFor(position + `?.[1] === ${moved[1]}`, 'restored cube');
    await waitForRegion(pid, [...moved, ...original], false);
    await view.evaluate(panel + '.querySelector(".grip").focus(); true');
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13, text: '\r'});
    await view.waitFor('!' + panel + ' && !!document.querySelector("editor-view-axes")', 'keyboard docking');
    await view.click('button[aria-controls="scene-viewport-options"]');
    await view.evaluate(`(() => {
        const mode = [...document.querySelectorAll('.palette-settings label')]
            .find(label => label.textContent.includes('Orientation cube')).querySelector('select');
        mode.value = 'hide';
        mode.dispatchEvent(new Event('change', {bubbles: true}));
        return true;
    })()`);
    await view.waitFor('!document.querySelector("editor-view-axes").getClientRects().length', 'hidden cube');
    await view.click('.palette-settings button', {label: 'Reset tools'});
    await view.click('button[aria-controls="scene-viewport-options"]');
    await view.waitFor(position + `?.[1] === ${original[1]}`, 'reset cube');
    await waitForRegion(pid, [...original, ...outside], false);
    await view.evaluate(`(() => {
        const bridge = window.__TAURI_INTERNALS__;
        const handler = bridge.transformCallback(event => {
            if (event.payload.kind === 'pointer_down') window.nativePress = event.payload.button;
        });
        return bridge.invoke('plugin:event|listen', {event: 'editor://viewport-input', target: {kind: 'Any'}, handler});
    })()`);
    await native(pid, 'click', ...outside);
    await view.waitFor('window.nativePress === "left"', 'native scene input outside the tools');
}, {openSample: false}));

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
        ' menu.style.left = (surface.left + 16) + "px"; menu.style.top = (surface.top + 160) + "px";' +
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
    const info = await waitForRegion(pid, points, false);
    assert.equal(info.viewport_visible, true);
    assert.deepEqual(info.clip.points_visible, [false, true]);
    assert.equal((await view.invoke('editor_viewport_status')).visible, true);

    await native(pid, 'click', outsideX, outsideY);
    await view.waitFor('!document.querySelector("#editor-game-menu:popover-open")', 'native outside click dismisses the menu');
    assert.deepEqual((await waitForRegion(pid, points, true)).clip.points_visible, [true, true]);
    assert.deepEqual((await view.invoke('editor_snapshot')).selection, before.selection);

    await view.click(gameMenu);
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.waitFor(status + '.then(s => !s.visible && !!document.querySelector("dialog:modal"))', 'modal suppresses the viewport');
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
    await view.waitFor(status + '.then(s => s.visible && !document.querySelector("dialog:modal"))', 'modal close restores the viewport');
    assert.deepEqual((await waitForRegion(pid, points, true)).clip.points_visible, [true, true]);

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
    assert.equal((await native(pid, 'info')).viewport_visible, true);
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
}));

test('Stock Play advances simulation ticks with the Layout popover open', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 60_000,
}, () => withEditor('stock-play-layout', async ({view, root}) => {
    await view.evaluate(`(() => {
        const select = document.querySelector('#project-template');
        select.value = 'first_playable';
        select.dispatchEvent(new Event('change', {bubbles: true}));
        return true;
    })()`);
    await view.fill('#project-name', 'Stock Play');
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type=submit]');
    await view.waitFor('!!document.querySelector("editor-workspace")', 'the stock workspace');
    await view.click('workspace-toolbar button', {label: 'Play'});
    const inspect = 'window.__TAURI_INTERNALS__.invoke("editor_runtime_inspect", {offset: 0, limit: 1})';
    const menuOpen = '!!document.querySelector("#editor-workspace-docks:popover-open")';
    await view.waitFor(inspect + '.then(s => s.tick > 0)', 'the running stock simulation');
    await view.click('button[popovertarget="editor-workspace-docks"]');
    await view.waitFor(menuOpen, 'the open Layout popover');
    const before = await view.invoke('editor_runtime_inspect', {offset: 0, limit: 1});
    await view.waitFor(inspect + '.then(s => s.run_id === ' + JSON.stringify(before.run_id) +
        ' && s.tick >= ' + (before.tick + 10) + ' && ' + menuOpen + ')', 'simulation progress with Layout open');
}, {openSample: false}));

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
