import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, mkdtemp, readdir, readFile, realpath, writeFile} from 'node:fs/promises';
import {isAbsolute, join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {assertNormalMapFrame, writeNormalMapFixture} from './native-normal-map-fixture.mjs';

const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const snapshotCall = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const desktop = process.platform === 'win32' && !!packageDirectory;
const sdkLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;

test('Native viewport picks geometry, drags a visible X handle, and undoes the edit', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, async () => {
    const frames = sdkLayer ? await createCaptureDirectory(sdkLayer) : null;
    const environment = frames ? {
        VK_LAYER_PATH: sdkLayer,
        VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames,
        VK_SCREENSHOT_FRAMES: '0-63',
    } : {};

    await withEditor('native-viewport', async ({view, root, pid}) => {
        assert.ok(pid, 'Expected the process launched by this fixture');
        await view.resize(1120, 780);
        const fixture = await createCubeFixture(view);
        const {front, rear} = fixture;
        const edit = command => editScene(view, command);
        const set = action => viewportAction(view, action);
        const setRear = (position, scale) => setTransform(view, rear, position, scale);

        await edit({type: 'select', keys: [front]});
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(status =>' +
            ' status.visible && status.draw_calls >= 2 && status.scene_load?.stage === "presented")',
            'both native mesh draws');
        await set({type: 'frame_selection'});
        await set({type: 'set_projection', projection: 'orthographic'});
        await set({type: 'orient', orientation: 'front'});
        await set({type: 'set_tool', tool: 'hand'});
        await set({type: 'set_grid', visible: false});
        await set({type: 'set_colliders', visible: false});
        await set({type: 'set_show_vertices', visible: false});
        await set({type: 'set_shading', shading: 'wireframe'});
        await edit({type: 'select', keys: []});
        await view.waitFor(snapshotCall + '.then(scene => scene.selection.length === 0)', 'cleared selection');

        const native = await pointer(pid, 'info');
        const {width, height, dpi} = native;
        const surface = await view.waitFor(
            'window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(status =>' +
            ' status.visible && status.width > 0 && status.height > 0 && status)',
            'the Vulkan backbuffer extent',
        );
        assert.ok(width > 0 && height > 0 && dpi > 0);

        if (frames) {
            const captureSettled = async label => {
                let previous;
                for (let attempt = 0; attempt < 4; attempt++) {
                    const captured = await readdir(frames);
                    const latest = Math.max(-1, ...captured.filter(file => /^\d+\.ppm$/.test(file)).map(Number.parseFloat));
                    // Request a fresh frame with the same shading after the edit has been presented.
                    await set({type: 'set_shading', shading: 'wireframe'});
                    const frame = await captureNewest(frames, root, label, surface, latest);
                    if (previous?.data.equals(frame.data)) return frame;
                    previous = frame;
                }
                assert.fail('The static Wireframe image did not settle for ' + label);
            };
            const presentRear = async (position, scale) => {
                await setRear(position, scale);
                const {scene_revision: revision} = await view.invoke('editor_snapshot');
                await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => ' +
                    's.scene_load?.stage === "presented" && s.scene_load.scene_revision === ' + revision + ')',
                    'the rendered transform revision');
            };
            const foreground = await captureSettled('foreground-only');
            await presentRear([0, 0, -1.25], [0.7, 0.7, 0.7]);
            const covered = await captureSettled('rear-fully-hidden');
            assert.ok(foreground.data.equals(covered.data), 'A fully hidden mesh must not affect Wireframe pixels');
            await presentRear([0.72, 0, -1.25], [0.7, 0.7, 0.7]);
            const partial = await captureSettled('rear-partly-visible');
            const partlyVisible = externallyChangedPixels(foreground.data, partial.data, 'Rear mesh');
            await presentRear([20, 0, -1.25], [0.7, 0.7, 0.7]);
            await set({type: 'set_plane', plane: 'xy'});
            await set({type: 'set_grid', visible: true});
            const grid = await captureSettled('grid-behind-foreground');
            const gridPixels = externallyChangedPixels(foreground.data, grid.data, 'Grid', surface.width);
            assert.ok(gridPixels < surface.width * surface.height * 0.35, 'Grid toggle unexpectedly changes the entire viewport background');
            await writeFile(join(root, 'pixel-checks.json'), JSON.stringify({
                width: surface.width, height: surface.height, fullyCoveredChangedPixels: 0, partlyVisible, gridPixels,
            }, null, 2));
        }

        await set({type: 'set_grid', visible: false});
        await set({type: 'set_shading', shading: 'lit'});
        await set({type: 'set_tool', tool: 'move'});

        const x = Math.floor(width / 2);
        const y = Math.floor(height / 2);
        await pointer(pid, 'click', x, y);
        const key = JSON.stringify(front);
        const treeItem = 'scene-entities-panel [role="treeitem"][data-key=' + key + ']';
        await view.waitFor(snapshotCall + '.then(scene => scene.selection[0] === ' + key + ')', 'the mesh selected from the viewport');
        await view.waitFor('document.querySelector("inspector-panel .object-identity h3")?.textContent.trim() === "Foreground Cube"',
            'the viewport selection in Inspector');
        assert.equal(await view.evaluate('document.querySelector(' + JSON.stringify(treeItem) + ')?.getAttribute("aria-selected")'), 'true');

        const baseline = await view.invoke('editor_snapshot');
        const before = baseline.document.entities.find(entity => entity.key === front).transform;
        // Win32 client coordinates can differ from the Vulkan backbuffer on HiDPI.
        const xHandle = x + Math.round(54 * dpi / 96 * width / surface.width);
        await pointer(pid, 'drag', xHandle, y, xHandle + 44, y);
        const positionX = 'scene.document.entities.find(entity => entity.key === ' + key + ').transform.position[0]';
        await view.waitFor(snapshotCall + '.then(scene => ' + positionX + ' > ' + (before.position[0] + 0.05) + ')',
            'the committed X-axis drag');
        const after = (await view.invoke('editor_snapshot')).document.entities.find(entity => entity.key === front).transform;
        assert.deepEqual(after.position.slice(1), before.position.slice(1));
        assert.deepEqual(after.rotation, before.rotation);
        assert.deepEqual(after.scale, before.scale);

        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshotCall + '.then(scene => ' + positionX + ' === ' + before.position[0] + ')',
            'one Undo restoring the drag');
        assert.deepEqual((await view.invoke('editor_snapshot')).document, baseline.document);
        await writeFile(join(root, 'native-pointer-result.json'), JSON.stringify({
            native,
            surface,
            x,
            y,
            xHandle,
            before,
            after
        }, null, 2));
    }, {environment});
});

test('Native Scene right-click creates a primitive at the work-plane point and right-drag stays in the viewport', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, () => withEditor('native-scene-context', async ({view, root, pid}) => {
    const statusCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
    const stateCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    await view.resize(1120, 780);
    const fixture = await createCubeFixture(view);
    await editScene(view, {type: 'select', keys: [fixture.front]});
    const status = await view.waitFor(statusCall + '.then(status =>' +
        ' status.visible && status.draw_calls >= 2 && status.scene_load?.stage === "presented" && status)',
        'both native fixture meshes');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'top'});
    await viewportAction(view, {type: 'set_projection', projection: 'orthographic'});
    await viewportAction(view, {type: 'set_plane', plane: 'xz'});
    await viewportAction(view, {type: 'set_snap_increments', translation: 0.25, rotation_degrees: 15, scale: 0.1});
    await viewportAction(view, {type: 'set_snap', enabled: true});
    const native = await pointer(pid, 'info');
    const before = await view.invoke('editor_snapshot');
    // Use an upper-left client point where the menu can open without being clamped.
    const x = Math.round(native.width * 0.22);
    const y = Math.round(native.height * 0.24);
    const expected = await view.evaluate('(() => {const box = document.querySelector("scene-viewport .surface").getBoundingClientRect();' +
        ' return [box.left + box.width * ' + x / native.width +
        ', box.top + box.height * ' + y / native.height + '];})()');

    await view.evaluate('(() => {' +
        ' const bridge = window.__TAURI_INTERNALS__; window.nativeContextFixtures = [];' +
        ' const handler = bridge.transformCallback(event => window.nativeContextFixtures.push(event.payload));' +
        ' return bridge.invoke("plugin:event|listen", {event: "editor://viewport-context-menu", target: {kind: "Any"}, handler});' +
        ' })()');
    await focusNativeEditor(pid);
    await pointer(pid, 'context-click', x, y);
    const menuContext = await view.waitFor('window.nativeContextFixtures[0]', 'the native right-click context');
    assert.equal(menuContext.scene_id, before.active_scene_id);
    assert.equal(menuContext.revision, before.revision);
    assert.ok(Number.isSafeInteger(menuContext.workspace_generation));
    assert.ok(Math.abs(menuContext.client_x - expected[0]) < 3);
    assert.ok(Math.abs(menuContext.client_y - expected[1]) < 3);
    const point = menuContext.position;
    assert.ok(Array.isArray(point) && point.length === 3 && point.every(Number.isFinite));
    assert.ok(Math.abs(point[1]) < 0.001 && Math.hypot(point[0], point[2]) >= 0.25);
    assert.ok(point.every(value => Math.abs(value * 4 - Math.round(value * 4)) < 0.001));

    const popup = await waitForNativeMenu(pid, 1);
    assert.equal(popup.viewport_visible, true, 'Keep the Vulkan child visible underneath the menu');
    const whileMenuOpen = await view.invoke('editor_viewport_status');
    assert.equal(whileMenuOpen.visible, true, 'Keep the Scene viewport visible underneath the menu');
    assert.equal(await view.evaluate('!!document.querySelector("[role=menu]")'), false,
        'The native menu does not require a WebView overlay');
    await pointer(pid, 'menu-open-create');
    const submenu = await waitForNativeMenu(pid, 2);
    assert.equal(submenu.viewport_visible, true, 'Keep the Vulkan child visible underneath the submenu');
    await pointer(pid, 'menu-pick-cube');
    const after = await view.waitFor(snapshotCall + '.then(scene => scene.document.entities.length === ' +
        (before.document.entities.length + 1) + ' && scene)', 'the new primitive placed by the native menu');
    const placed = after.document.entities.find(entity => !before.document.entities.some(previous => previous.key === entity.key));
    assert.equal(placed.name, 'Cube');
    assert.deepEqual(placed.transform.position, point);
    assert.deepEqual(after.selection, [placed.key], 'The new cube is selected for editing');
    assert.deepEqual((await pointer(pid, 'menu-info')).menus, [], 'The popup closes after choosing Cube');
    await view.waitFor(statusCall + '.then(status => status.visible && status.width > 0)', 'the Scene viewport restored');
    await pointer(pid, 'transform-tool', 0x45);
    await view.waitFor(stateCall + '.then(s => s.focused && s.settings.tool === "rotate")',
        'Rotate selected by E immediately after creation');
    await pointer(pid, 'transform-tool', 0x52);
    await view.waitFor(stateCall + '.then(s => s.focused && s.settings.tool === "scale")',
        'Scale selected by R immediately after creation');

    const beforeDrag = await view.invoke('editor_viewport_editor_state');
    await pointer(pid, 'right-drag', x, y, x + Math.round(native.width * 0.15), y + 4);
    await delay(250);
    assert.equal(await view.evaluate('window.nativeContextFixtures.length'), 1, 'right-drag must not request another context menu');
    assert.deepEqual((await pointer(pid, 'menu-info')).menus, [], 'Right-drag must not open a popup');
    const afterDrag = await view.invoke('editor_viewport_editor_state');
    assert.equal(afterDrag.gesture, null);
    assert.equal(afterDrag.settings.view, beforeDrag.settings.view);

    await writeFile(join(root, 'native-scene-context.json'), JSON.stringify({
        native, status, expected, menuContext, popup, submenu, whileMenuOpen, placed,
    }, null, 2));
}));

test('Scene diagnostics find a suspended mesh and cycle surface views without editing the scene', {
    skip: !desktop, timeout: 100_000,
}, () => withEditor('scene-diagnostics', async ({view}) => {
    const {rear} = await createCubeFixture(view);
    await setTransform(view, rear, [0, 3, 0.60], [1, 1, 1]);
    await editScene(view, {type: 'select', keys: []});
    const before = await view.invoke('editor_snapshot');
    const state = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    const status = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
    await view.waitFor(status + '.then(s => s.visible && s.draw_calls >= 2 && s.scene_load?.stage === "presented")',
        'both diagnostic fixture meshes');
    for (const shading of ['normals', 'slope', 'lighting', 'complexity', 'overdraw', 'lit']) {
        await viewportAction(view, {type: 'set_shading', shading});
        await view.waitFor(state + '.then(s => s.settings.shading === "' + shading + '" && !s.error)',
            shading + ' inspection');
        if (shading === 'slope') {
            await viewportAction(view, {type: 'set_slope_limit', degrees: 36});
            await view.waitFor(state + '.then(s => s.settings.slope_limit_degrees === 36)', 'custom slope limit');
        }
        await view.waitFor(status + '.then(s => s.visible && s.draw_calls > 0)', 'rendering ' + shading);
    }
    await view.click('button[aria-label="Problems"]');
    await view.click('editor-problems-panel button', {label: 'Scan scene'});
    await view.waitFor('document.querySelector("editor-problems-panel")?.innerText.includes("Possible floating")',
        'gap below the rear cube');
    const after = await view.invoke('editor_snapshot');
    assert.equal(after.scene_revision, before.scene_revision);
    assert.deepEqual(after.document, before.document);
    await view.fill('input[aria-label="Filter problems"]', 'Sampled gap');
    await view.waitFor('document.querySelectorAll("editor-problems-panel li button").length === 1',
        'filtered geometry finding');
    await view.click('editor-problems-panel li button');
    await view.waitFor(snapshotCall + '.then(s => s.selection[0] === ' + JSON.stringify(rear) + ')',
        'selected diagnostic result');
}));

test('Hierarchy mesh controls hide geometry and let native picks pass through locked meshes', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 90_000,
}, () => withEditor('native-mesh-controls', async ({view, root, pid}) => {
    await view.resize(1200, 820);
    await view.fill('#project-name', 'Mesh Controls QA');
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type=submit]');
    await view.waitFor(snapshotCall + '.then(s => s.project.name === "Mesh Controls QA")', 'a stock project');
    const {front, rear} = await createCubeFixture(view);
    await setTransform(view, rear, [0, 0, -1.25], [0.7, 0.7, 0.7]);
    const select = keys => editScene(view, {type: 'select', keys});
    await select([front]);
    const status = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
    await view.waitFor(status + '.then(s => s.visible && s.scene_load?.stage === "presented")', 'the native scene');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'front'});
    await viewportAction(view, {type: 'set_projection', projection: 'orthographic'});
    const {width, height} = await pointer(pid, 'info');
    const pick = async key => {
        await select([]);
        await pointer(pid, 'click', Math.floor(width / 2), Math.floor(height / 2));
        await view.waitFor(snapshotCall + '.then(s => s.selection[0] === ' + JSON.stringify(key) + ')', 'pick ' + key);
    };
    const toggle = async (label, field, expected) => {
        const before = await view.invoke('editor_snapshot');
        await view.click('scene-entities-panel .hierarchy-actions button[aria-label="' + label + ' in Scene view"]');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s => s.' +
            field + '.includes(' + JSON.stringify(front) + ') === ' + expected + ')', label);
        assert.equal((await view.invoke('editor_snapshot')).revision, before.revision);
    };
    await pick(front);
    await toggle('Lock picking', 'pick_locked_meshes', true);
    await pick(rear);
    await select([front]);
    await toggle('Allow picking', 'pick_locked_meshes', false);
    await pick(front);
    const shown = await view.invoke('editor_viewport_status');
    await toggle('Hide mesh', 'hidden_meshes', true);
    await view.waitFor(status + '.then(s => s.instances < ' + shown.instances + ')', 'hidden foreground geometry');
    await pick(rear);
    await select([front]);
    await toggle('Show mesh', 'hidden_meshes', false);
    await view.waitFor(status + '.then(s => s.instances === ' + shown.instances + ')', 'restored foreground geometry');
    await pick(front);
    await select([rear]);
    await view.waitFor('document.querySelector(\'scene-entities-panel [aria-selected="true"]\')?.dataset.key === ' +
        JSON.stringify(rear), 'the hierarchy to select the rear mesh');
    const revision = (await view.invoke('editor_snapshot')).revision;
    await view.click('scene-entities-panel button[aria-label="Isolate selection"]');
    await view.waitFor(status + '.then(s => s.instances === 1)', 'only the isolated rear mesh');
    assert.equal((await view.invoke('editor_snapshot')).revision, revision);
    await pick(rear);
    await view.click('editor-isolation-status button[aria-label="Exit isolation"]');
    await view.waitFor(status + '.then(s => s.instances === ' + shown.instances + ')', 'restored Scene visibility');
    await pick(front);
}, {openSample: false}));

test('Native Scene ruler measures a vertical face without altering the document', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 80_000,
}, () => withEditor('native-scene-ruler', async ({view, root, pid}) => {
    await view.resize(1200, 820);
    await view.fill('#project-name', 'Native Ruler QA');
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type=submit]');
    await view.waitFor(snapshotCall + '.then(s => s.project.name === "Native Ruler QA")', 'a stock project');
    const {front} = await createCubeFixture(view);
    await editScene(view, {type: 'select', keys: [front]});
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status")' +
        '.then(s => s.visible && !s.error && s.draw_calls >= 2 && s.scene_load?.stage === "presented")',
        'both native fixture meshes');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'front'});
    await viewportAction(view, {type: 'set_projection', projection: 'orthographic'});
    await viewportAction(view, {type: 'set_plane', plane: 'xz'});
    await viewportAction(view, {type: 'set_snap', enabled: true});
    const before = await view.invoke('editor_snapshot');
    await view.evaluate('(() => {' +
        ' const bridge = window.__TAURI_INTERNALS__; window.rulerContextFixtures = [];' +
        ' const handler = bridge.transformCallback(event => window.rulerContextFixtures.push(event.payload));' +
        ' return bridge.invoke("plugin:event|listen", {event: "editor://viewport-context-menu", target: {kind: "Any"}, handler});' +
        ' })()');
    const native = await pointer(pid, 'info');
    const y = Math.round(native.height / 2);
    const click = fraction => pointer(pid, 'right-click', Math.round(native.width * fraction), y);
    const status = '[role="status"][aria-label="Scene measurement"]';
    const measurementText = 'document.querySelector(' + JSON.stringify(status) + ')?.textContent.trim()';
    const hitAt = async (fraction, index) => {
        await click(fraction);
        const hit = await view.waitFor(`window.rulerContextFixtures[${index}]`, 'the native ruler hit');
        assert.equal(hit.position, null, 'The perpendicular view ray has no XZ placement hit');
        assert.equal(hit.play_position, undefined, 'A vertical face is not a walkable hit');
        assert.ok(hit.measurement_position.every(Number.isFinite));
        await waitForNativeMenu(pid, 1);
        return hit;
    };
    await focusNativeEditor(pid);
    const first = await hitAt(.46, 0);
    await pointer(pid, 'menu-start-measurement');
    await view.waitFor(measurementText, 'the first measurement point');
    const second = await hitAt(.54, 1);
    await pointer(pid, 'menu-measure-to-here');
    const displayed = await view.waitFor(measurementText + '?.match(/^Distance (.+) scene units$/)?.[1]', 'the measured distance');
    const distance = Math.hypot(...first.measurement_position.map((value, axis) => value - second.measurement_position[axis]));
    assert.ok(distance > .02);
    assert.ok(Math.abs(Number(displayed) - distance) < .011, `Expected ${distance} scene units, received ${displayed}`);
    await hitAt(.52, 2);
    await pointer(pid, 'menu-clear-measurement');
    await view.waitFor('!document.querySelector(' + JSON.stringify(status) + ')', 'the cleared ruler');
    const after = await view.invoke('editor_snapshot');
    assert.equal(after.revision, before.revision);
    assert.deepEqual(after.document, before.document);
    await writeFile(join(root, 'native-scene-ruler.json'), JSON.stringify({first, second, distance, displayed}, null, 2));
}, {openSample: false}));

test('Escape dismisses the native Scene menu and returns keyboard focus to the viewport', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, () => withEditor('native-scene-menu-escape', async ({view, pid}) => {
    await view.resize(1120, 780);
    const {front} = await createCubeFixture(view);
    await editScene(view, {type: 'select', keys: [front]});
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s =>' +
        ' s.visible && s.draw_calls >= 2 && s.scene_load?.stage === "presented")', 'both native fixture meshes');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'top'});
    await viewportAction(view, {type: 'set_projection', projection: 'orthographic'});
    await viewportAction(view, {type: 'set_plane', plane: 'xz'});
    await viewportAction(view, {type: 'set_tool', tool: 'scale'});
    await focusNativeEditor(pid);
    const native = await pointer(pid, 'info');
    await pointer(pid, 'context-click', Math.round(native.width * 0.22), Math.round(native.height * 0.24));
    await waitForNativeMenu(pid, 1);
    await pointer(pid, 'menu-escape');
    await waitForNativeMenu(pid, 0);
    const stateCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    await view.waitFor(stateCall + '.then(s => s.focused && s.settings.tool === "scale")',
        'Scene focus restored after Escape');
    await pointer(pid, 'transform-tool', 0x45);
    await view.waitFor(stateCall + '.then(s => s.focused && s.settings.tool === "rotate")',
        'Rotate selected by E without clicking back into the viewport');
    assert.deepEqual((await view.invoke('editor_snapshot')).selection, [front]);
}));

test('Native Rotate and Scale stay available after Hierarchy creates a near-clipped cube', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, () => withEditor('native-near-clip-transforms', async ({view, root}) => {
    const statusCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
    const stateCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    const toolbar = 'editor-viewport-toolbar button';
    await view.resize(1120, 780);
    const {front} = await createCubeFixture(view);
    await editScene(view, {type: 'select', keys: [front]});
    await view.waitFor(statusCall + '.then(s => s.visible && s.draw_calls >= 2 && s.scene_load?.stage === "presented")',
        'both native fixture meshes');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'top'});
    await viewportAction(view, {type: 'set_projection', projection: 'perspective'});
    await viewportAction(view, {type: 'zoom', factor: 0.1});
    const closeCamera = await view.waitFor(stateCall +
        '.then(s => s.camera_position[1] > 0 && s.camera_position[1] < 0.5 && s)',
        'the camera below the top of the intended cube');
    const before = await view.invoke('editor_snapshot');
    await view.click('scene-entities-panel button[aria-label="Create Object"]');
    await view.click('[role="menu"][aria-label="Create scene object"] [role="menuitem"]', {label: 'Cube'});
    const after = await view.waitFor(snapshotCall + '.then(scene => scene.document.entities.length === ' +
        (before.document.entities.length + 1) + ' && scene)', 'the new primitive placed from Hierarchy');
    const placed = after.document.entities.find(entity => !before.document.entities.some(previous => previous.key === entity.key));
    assert.equal(placed.name, 'Cube');
    assert.deepEqual(placed.transform.position, [0, 0, 0]);
    assert.deepEqual(after.selection, [placed.key], 'The new cube is selected for editing');
    const framedCamera = await view.waitFor(stateCall + '.then(s => s.camera_position[1] > 0.5 && ' +
        's.camera_target.every(value => Math.abs(value) < 0.001) && s)',
        'the new cube framed clear of the near plane');
    assert.ok(framedCamera.camera_distance > closeCamera.camera_distance);

    await view.click(toolbar, {label: 'Scale'});
    const scale = await view.waitFor(stateCall + '.then(s => s.settings.tool === "scale" && s.settings.tool)',
        'Scale selected from the Scene toolbar');
    await view.click(toolbar, {label: 'Rotate'});
    const rotate = await view.waitFor(stateCall + '.then(s => s.settings.tool === "rotate" && s.settings.tool)',
        'Rotate selected from the Scene toolbar');
    assert.deepEqual((await view.invoke('editor_snapshot')).selection, [placed.key]);

    await writeFile(join(root, 'native-near-clip-transforms.json'), JSON.stringify({
        closeCamera,
        framedCamera,
        placed,
        tools: [scale, rotate],
    }, null, 2));
}));

test('Native Scene flight adopts keys held before right-click and accelerates with sustained Shift', {
    skip: desktop && process.env.GAME_ENGINE_EDITOR_E2E_PHYSICAL_INPUT === '1' ?
        false : 'Set GAME_ENGINE_EDITOR_E2E_PHYSICAL_INPUT=1 on a dedicated Windows desktop',
    timeout: 100_000,
}, () => withEditor('native-scene-flight', async ({view, root, pid}) => {
    const stateCall = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    const readState = () => view.invoke('editor_viewport_editor_state');
    const distance = (a, b) => Math.hypot(...a.map((value, axis) => value - b[axis]));
    await view.resize(1120, 780);
    const fixture = await createCubeFixture(view);
    await editScene(view, {type: 'select', keys: [fixture.front]});
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(status =>' +
        ' status.visible && status.draw_calls >= 2 && status.scene_load?.stage === "presented")', 'the Scene flight fixture');
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'orient', orientation: 'front'});
    const native = await pointer(pid, 'info');
    const authored = await view.invoke('editor_snapshot');
    const initial = await readState();
    assert.equal(initial.focused, false, 'Start with the WebView holding keyboard focus');
    let firstPosition;
    let earlySpeed;
    let sustainedSpeed;
    const measure = async period => {
        const start = await readState();
        const time = performance.now();
        await delay(period);
        const end = await readState();
        return distance(start.camera_position, end.camera_position) / ((performance.now() - time) / 1000);
    };
    await Promise.all([
        pointer(pid, 'flight-held-keys', Math.round(native.width / 2), Math.round(native.height / 2)),
        (async () => {
            const initialFlight = await view.waitFor(stateCall + '.then(s => s.gesture === "fly" && s.focused && s)', 'right-button flight capture');
            firstPosition = initialFlight.camera_position;
            earlySpeed = await measure(200);
            await delay(870);
            sustainedSpeed = await measure(230);
        })(),
    ]);
    assert.ok(earlySpeed > 5, 'W and Shift already held before RMB must move the camera promptly');
    assert.ok(sustainedSpeed > earlySpeed * 1.25, 'Holding Shift while moving should reach the second boost');
    const released = await view.waitFor(stateCall + '.then(s => s.gesture === null && s)', 'flight released');
    await delay(160);
    assert.deepEqual((await readState()).camera_position, released.camera_position, 'Releasing RMB stops flight');
    assert.equal(await view.evaluate('!!document.querySelector("[role=menu]")'), false, 'Flight suppresses the context click');
    assert.deepEqual((await view.invoke('editor_snapshot')).document, authored.document, 'Flight never edits the scene');
    await writeFile(join(root, 'scene-flight.json'), JSON.stringify({
        start: initial.camera_position, firstPosition, end: released.camera_position, earlySpeed, sustainedSpeed,
    }, null, 2));
}));

test('Native Surface Snap seats the moved cube and the magnet uses the toolbar step', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
}, () => withEditor('native-surface-snap', async ({view, root, pid}) => {
    await view.resize(1280, 920);
    const {front, rear} = await createCubeFixture(view);
    await setTransform(view, rear, [1.5, 0, -2], [1, 1, 1]);
    await editScene(view, {type: 'select', keys: [front]});
    const ready = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
    const surface = await view.waitFor(ready +
        '.then(s=>s.visible && s.draw_calls>=2 && s.scene_load?.stage==="presented" && s)',
        'the two native snap candidates');
    await viewportAction(view, {type: 'set_tool', tool: 'move'});
    await viewportAction(view, {type: 'set_projection', projection: 'orthographic'});
    await viewportAction(view, {type: 'orient', orientation: 'front'});
    await viewportAction(view, {type: 'frame_selection'});
    await viewportAction(view, {type: 'zoom', factor: 2});

    const toolbar = 'editor-viewport-toolbar';
    const magnet = toolbar + ' button[aria-label="Snap"]';
    const contact = toolbar + ' button[aria-label="Surface Snap"]';
    const step = toolbar + ' .move-step input';
    await view.fill(step, '0.25');
    await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
    const settings = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s=>s.settings)';
    await view.waitFor(settings + '.then(s=>s.move_snap===0.25)', 'the independent 0.25 move step');
    await view.click(magnet);
    await view.waitFor(settings + '.then(s=>s.snap && !s.surface_snap)', 'grid snap enabled');
    const native = await pointer(pid, 'info');
    const centerX = Math.round(native.width / 2);
    const centerY = Math.round(native.height / 2);
    const orthoHeight = 4 * Math.sqrt(3) / 2 * 1.35 / Math.min(1, surface.width / surface.height);
    const unitsPerPixel = orthoHeight / native.height;
    const targetX = Math.round(centerX + 1.59 / unitsPerPixel);
    const original = (await view.invoke('editor_snapshot')).document.entities.find(entity => entity.key === front).transform;
    await focusNativeEditor(pid);
    const move = async (expectedX, expectedZ, label, grabOffset = 0) => {
        await pointer(pid, 'viewport-drag', centerX + grabOffset, centerY, targetX + grabOffset, centerY);
        const entity = 's.document.entities.find(e=>e.key===' + JSON.stringify(front) + ')';
        return view.waitFor(snapshotCall + '.then(s=>{const transform=' + entity + '.transform;' +
            ' return Math.abs(transform.position[0]-' + expectedX + ')<' + unitsPerPixel * 1.25 +
            ' && Math.abs(transform.position[2]-' +
            '(' + expectedZ + '))<.015 && transform;})', label);
    };
    const grid = await move(1.5, original.position[2], 'the grid-snapped center drag');
    assert.equal(grid.position[0], 1.5);
    const undo = async label => {
        await view.click('workspace-toolbar button', {label: 'Undo'});
        return view.waitFor(snapshotCall + '.then(s=>{const transform=s.document.entities.find(e=>e.key===' +
            JSON.stringify(front) + ').transform; return transform.position[0]===0 && transform;})', label);
    };
    await undo('grid move undone');
    await view.click(contact);
    await view.waitFor(settings + '.then(s=>s.snap && s.surface_snap)', 'surface snap independently enabled');
    const grabOffset = Math.max(2, Math.round(4 * native.dpi / 96 * native.width / surface.width));
    const snapped = await move(1.5, -1.0, 'combined snap commits an off-grid drag to the grid and surface', grabOffset);
    assert.deepEqual(snapped.rotation, original.rotation);
    assert.deepEqual(snapped.scale, original.scale);
    await undo('combined snap undone');
    await view.click(magnet);
    await view.waitFor(settings + '.then(s=>!s.snap && s.surface_snap)', 'surface snap without the grid magnet');
    const anchored = await move((targetX - centerX) * unitsPerPixel, -1.0,
        'surface snap retains the off-center grab offset', grabOffset);
    const restored = await undo('surface snap undone');
    assert.deepEqual(restored, original);

    // Both cubes share a diagonal face normal. Their world-aligned boxes would leave a 0.5-unit gap.
    const rotation = [0, Math.PI / 4, 0];
    await setTransform(view, front, original.position, original.scale, rotation);
    await setTransform(view, rear, [1.5, 0, -2], [1, 1, 1], rotation);
    const angledBaseline = await view.invoke('editor_snapshot');
    await view.waitFor(ready + '.then(s=>s.scene_load?.stage==="presented" && s.scene_load.scene_revision >= ' +
        angledBaseline.scene_revision + ')', 'the renderer has received both rotated cubes');
    await pointer(pid, 'viewport-drag', centerX, centerY, targetX, centerY);
    const angled = await view.waitFor(snapshotCall + '.then(s=>{' +
        ' const transform=s.document.entities.find(e=>e.key===' + JSON.stringify(front) + ').transform;' +
        ' const [x, , z]=transform.position;' +
        ' return !s.transaction && Math.abs((x - 1.5 + z + 2) * Math.SQRT1_2 - 1) < .015 && transform;' +
        '})', 'the rotated cube contacts the target face using its actual vertices');
    const originalAngled = angledBaseline.document.entities.find(entity => entity.key === front).transform;
    assert.deepEqual(angled.rotation, originalAngled.rotation);
    assert.deepEqual(angled.scale, originalAngled.scale);
    assert.deepEqual(await undo('angled surface snap undone'), originalAngled);
    await writeFile(join(root, 'surface-snap.json'), JSON.stringify({grid, snapped, anchored, restored, angled}, null, 2));
}));

test('Native Play renders normal UVs, mirrored tangents, and reflected instances', {
    skip: desktop && sdkLayer ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 100_000,
}, async () => {
    const frames = await createCaptureDirectory(sdkLayer);
    await withEditor('native-normal-maps', async ({view, root}) => {
        const manifestPath = await writeNormalMapFixture(join(root, 'normal-map-project'));
        await view.invoke('editor_open_project', {
            manifestPath, expectedRevision: null, discardUnsaved: false,
        });
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace")', 'the normal-map fixture workspace');
        await view.resize(1420, 840);
        const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
        await view.waitFor(viewport + '.then(status => status.visible && status.draw_calls > 0)',
            'the fixture in Scene view');
        const previous = Math.max(-1, ...(await readdir(frames))
            .filter(file => /^\d+\.ppm$/.test(file)).map(file => Number.parseInt(file)));
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(snapshotCall + '.then(s => s.mode === "play")', 'Play mode');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")' +
            '.then(s => s.settings.view === "game")', 'Game viewport selected');
        // Play can resize the child surface while the final toolbar settles.
        await delay(500);
        const surface = await view.waitFor(viewport + '.then(status => status.visible && ' +
            'status.width > 0 && status.height > 0 && status.draw_calls === 4 && status.instances === 6 && status)',
            'two instanced batches and two individual surfaces in Game view');
        await delay(400);
        const captured = await captureNewest(frames, root, 'normal-map-fixture', surface, previous);
        const samples = assertNormalMapFrame(captured.data, surface);
        await writeFile(join(root, 'normal-map-pixels.json'), JSON.stringify(samples, null, 2));
    }, {
        openSample: false, environment: {
            VK_LAYER_PATH: sdkLayer,
            VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
            VK_SCREENSHOT_DIR: frames,
            VK_SCREENSHOT_FRAMES: '0-47',
        }
    });
});


test(
    'Four views, locked Inspector, native history and performance share the active scene',
    {
        skip: !desktop,
        timeout: 120_000,
    },
    () =>
        withEditor(
            'workbench-tools',
            async ({view, root}) => {
                await view.resize(1600, 960);
                await view.fill('#project-name', 'Workspace Tools QA');
                await view.fill('#destination', root);
                await view.click('app-project-setup button[type=submit]');
                await view.waitFor(
                    snapshotCall + '.then(s => s.project.name === "Workspace Tools QA")',
                    'a stock project',
                );
                const {front, rear} = await createCubeFixture(view);
                await editScene(view, {type: 'select', keys: [front]});
                const tool = async label => {
                    if (!(await view.evaluate('!!document.querySelector("#editor-workspace-docks:popover-open")'))) {
                        await view.click('.layout-trigger');
                    }
                    await view.click('#editor-workspace-docks button', {label});
                };
                await view.waitFor(
                    'document.querySelector("inspector-panel")?.innerText.includes("Foreground Cube")',
                    'foreground selection',
                );
                await tool('Lock Inspector');
                await view.waitFor('!!document.querySelector("editor-locked-inspectors input")', 'locked transform');
                await editScene(view, {type: 'select', keys: [rear]});
                await view.waitFor(
                    'document.querySelector("inspector-panel")?.innerText.includes("Rear Cube")',
                    'rear selection',
                );
                const input = 'editor-locked-inspectors input[aria-label="Foreground Cube position X"]';
                for (const value of ['2', '3']) {
                    await view.fill(input, value);
                    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13, text: '\r'});
                    await view.waitFor(
                        snapshotCall +
                            '.then(s => s.document.entities.find(e => e.key === ' +
                            JSON.stringify(front) +
                            ').transform.position[0] === ' +
                            value +
                            ')',
                        'locked transform edit',
                    );
                }
                assert.deepEqual((await view.invoke('editor_snapshot')).selection, [rear]);
                await tool('History');
                const current = 'editor-edit-history button[aria-current="step"]';
                await view.waitFor("!!document.querySelector('" + current + "')", 'native history cursor');
                const jump = async offset => {
                    await view.evaluate(`(() => {
            const rows = [...document.querySelectorAll('editor-edit-history li button')];
            const cursor = rows.findIndex(row => row.hasAttribute('aria-current'));
            rows[cursor + ${offset}].click();
            return true;
        })()`);
                };
                await jump(-2);
                await view.waitFor(
                    'document.querySelectorAll("editor-edit-history button.future:enabled").length === 2',
                    'two redo entries',
                );
                assert.equal(
                    (await view.invoke('editor_snapshot')).document.entities.find(e => e.key === front).transform
                        .position[0],
                    0,
                );
                await jump(2);
                await view.waitFor(
                    'document.querySelectorAll("editor-edit-history button.future").length === 0',
                    'restored edits',
                );
                assert.equal(
                    (await view.invoke('editor_snapshot')).document.entities.find(e => e.key === front).transform
                        .position[0],
                    3,
                );
                await tool('Performance');
                await view.waitFor(
                    'document.querySelector("editor-performance-panel")?.innerText.includes("MiB")',
                    'live process memory',
                );
                await view.click('[aria-label="Close workspace tool"]');
                await tool('Four views');
                await view.waitFor(
                    '[...document.querySelectorAll("editor-orthographic-tile img")].filter(img => img.naturalWidth > 0).length === 3',
                    'three rendered orthographic views',
                );
                const framed = (await view.invoke('editor_snapshot')).selection[0];
                assert.ok(framed);
                await editScene(view, {type: 'select', keys: []});
                await view.waitFor(
                    '!document.querySelector("editor-orthographic-tile [role=status]") && ' +
                        '!document.querySelector("inspector-panel .object-identity h3")',
                    'cleared selection',
                );
                await view.click('editor-orthographic-tile [role=group]');
                await view.waitFor(
                    snapshotCall + '.then(s => s.selection[0] === ' + JSON.stringify(framed) + ')',
                    'mesh picked through the top projection',
                );
                // Align the cubes along the front view. Both the image and the pick ray
                // must reach the selected rear cube when the foreground is cut away.
                await setTransform(view, rear, [3, 0, -3], [1, 1, 1]);
                await editScene(view, {type: 'select', keys: [rear]});
                const {workspace_generation: generation, revision} = await view.invoke('editor_authoring_scope');
                const project = (cutaway, pick) =>
                    view.invoke('editor_orthographic_view', {
                        request: {
                            generation,
                            revision,
                            axis: 'front',
                            width: 80,
                            height: 80,
                            frame: null,
                            fit_selection: true,
                            cutaway,
                            pick,
                        },
                    });
                assert.equal((await project(true, [0.5, 0.5])).selected, rear);
                assert.equal((await project(false, [0.5, 0.5])).selected, front);
                assert.notEqual((await project(true, null)).image, (await project(false, null)).image);
                await view.click('button[aria-label="Cutaway front"]');
                await view.waitFor(
                    'document.querySelector(\'button[aria-label="Cutaway front"]\')?.ariaPressed === "false"',
                    'full depth restored in front view',
                );
                await view.click('editor-orthographic-tile button', {label: 'Single'});
                await view.waitFor('!document.querySelector("editor-orthographic-tile")', 'single view restored');
                await tool('Level design');
                await view.waitFor(
                    'document.querySelector(\'[aria-label="Pin Assets"]\')?.ariaPressed === "true"',
                    'level design asset shelf',
                );
                await tool('Lighting');
                await view.waitFor('!!document.querySelector(".lighting-strip")', 'lighting controls');
                await tool('Animation');
                await view.waitFor('!!document.querySelector("editor-animation-workspace")', 'animation workspace');
                await tool('Build');
                await view.waitFor('!document.querySelector("editor-animation-workspace")', 'returned to Scene');
            },
            {openSample: false},
        ),
);

async function createCubeFixture(view) {
    const path = 'scenes/viewport-occlusion.json';
    const {workspace_generation: generation, revision} = await view.invoke('editor_authoring_scope');
    assert.ok(Number.isSafeInteger(generation) && generation > 0);
    const created = await view.invoke('editor_create_scene', {
        path, expectedRevision: revision, expectedGeneration: generation,
    });
    const sceneId = created.scenes.find(scene => scene.asset_path === path).id;
    if (created.active_scene_id !== sceneId) await editScene(view, {type: 'switch_scene', scene_id: sceneId});
    const scene = await view.invoke('editor_snapshot');
    assert.equal(scene.active_scene_id, sceneId);
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(status => status.visible)', 'the native viewport');
    const {asset} = await view.invoke('editor_ensure_primitive', {
        kind: 'cube', expectedRevision: scene.revision, expectedGeneration: generation,
    });

    async function addCube(name, position) {
        const before = await view.invoke('editor_snapshot');
        const after = await view.invoke('editor_import_model', {
            path: asset.path,
            position,
            expectedRevision: before.revision,
            expectedGeneration: generation,
            expectedScene: sceneId,
        });
        const added = after.document.entities.find(entity => !before.document.entities.some(previous => previous.key === entity.key));
        assert.ok(added, 'Expected the imported cube');
        await editScene(view, {type: 'rename', key: added.key, name});
        return added.key;
    }

    const front = await addCube('Foreground Cube', [0, 0, 0.60]);
    const rear = await addCube('Rear Cube', [20, 0, -1.25]);
    return {front, rear};
}

async function editScene(view, command) {
    const {revision} = await view.invoke('editor_snapshot');
    return view.invoke('editor_execute_incremental', {request: {expected_revision: revision, command}});
}

async function setTransform(view, key, position, scale, rotation = [0, 0, 0]) {
    return editScene(view, {
        type: 'set_transforms', space: 'local', snap: false,
        edits: [{key, transform: {position, rotation, scale}}]
    });
}

async function viewportAction(view, action) {
    const response = await view.evaluate('window.__TAURI_INTERNALS__.invoke("editor_viewport_action", ' +
        JSON.stringify({action}) + ').catch(error => ({qaError: String(error)}))');
    if (response.qaError) throw new Error(action.type + ' failed: ' + response.qaError);
    return response;
}

async function pointer(pid, action, ...positions) {
    const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
    const {stdout} = await promisify(execFile)(python, [
        '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'),
        action, ...positions.map(String),
    ], {timeout: 5000, windowsHide: true});
    const target = JSON.parse(stdout);
    assert.equal(target.pid, pid);
    if (action !== 'menu-focus') {
        assert.equal(target.foreground_unchanged, true, 'Test pointer must not change desktop focus');
    }
    return target;
}

async function focusNativeEditor(pid) {
    const deadline = Date.now() + 30_000;
    while (true) {
        try {
            await pointer(pid, 'menu-focus');
            return;
        } catch (error) {
            if (process.env.GAME_ENGINE_EDITOR_E2E_ALLOW_FOCUS_WAIT !== '1' ||
                !error.message.includes('requires the disposable Editor in the foreground') ||
                Date.now() >= deadline) throw error;
            await delay(300);
        }
    }
}

async function waitForNativeMenu(pid, count) {
    const deadline = Date.now() + 5_000;
    let info;
    do {
        info = await pointer(pid, 'menu-info');
        if (info.menus.length === count) return info;
        await delay(100);
    } while (Date.now() < deadline);
    assert.equal(info.menus.length, count, 'Visible native menu count');
}

async function createCaptureDirectory(layer) {
    const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
    assert.ok(root && isAbsolute(root) && isAbsolute(layer), 'Supply absolute output and Vulkan layer directories');
    await readFile(join(layer, 'VkLayer_screenshot.json'));
    await mkdir(root, {recursive: true});
    return mkdtemp(join(await realpath(root), 'vulkan-frames-'));
}

async function captureNewest(source, destination, label, {width, height}, previous = -1) {
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
        const indexes = (await readdir(source))
            .filter(file => /^\d+\.ppm$/.test(file))
            .map(file => Number.parseInt(file))
            .filter(index => index > previous)
            .sort((a, b) => b - a);
        for (const index of indexes) {
            const raw = await readFile(join(source, index + '.ppm'));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(raw.toString('ascii', 0, 120));
            if (!header || Number(header[1]) !== width || Number(header[2]) !== height ||
                raw.length !== header[0].length + width * height * 3) continue;
            await delay(100);
            const newest = (await readdir(source)).filter(file => /^\d+\.ppm$/.test(file)).map(file => Number.parseInt(file));
            if (newest.some(frame => frame > index)) break;
            await writeFile(join(destination, label + '.ppm'), raw);
            return {index, data: raw.subarray(header[0].length)};
        }
        await delay(75);
    }
    throw new Error('Did not capture a fresh ' + width + '×' + height + ' Vulkan frame for ' + label);
}

function externallyChangedPixels(baseline, next, overlay, boundaryWidth) {
    assert.equal(next.length, baseline.length);
    const histogram = new Map();
    for (let index = 0; index < baseline.length; index += 3) {
        const color = baseline.readUIntBE(index, 3);
        histogram.set(color, (histogram.get(color) ?? 0) + 1);
    }
    const [backdrop] = [...histogram.entries()].sort((a, b) => b[1] - a[1])[0];
    let foreground = 0;
    let changed = 0;
    for (let index = 0; index < baseline.length; index += 3) {
        const before = baseline.readUIntBE(index, 3);
        const after = next.readUIntBE(index, 3);
        if (before !== backdrop) {
            foreground++;
            if (before !== after) {
                // A one-pixel wire edge can extend outside the filled surface at the silhouette.
                // Grid can blend at that boundary; interior mesh pixels must be identical.
                const silhouette = boundaryWidth && isSilhouettePixel(baseline, index / 3, boundaryWidth, backdrop);
                assert.ok(silhouette, overlay + ' changed an interior mesh pixel at index ' + index / 3);
            }
        } else if (before !== after) changed++;
    }
    assert.ok(foreground > 1000 && changed > 1000, overlay + ' needs distinct foreground and exterior pixels');
    return changed;
}

function isSilhouettePixel(pixels, index, width, backdrop) {
    const row = Math.floor(index / width);
    const column = index % width;
    const height = pixels.length / (width * 3);
    const neighbors = [
        column > 0 ? index - 1 : null,
        column < width - 1 ? index + 1 : null,
        row > 0 ? index - width : null,
        row < height - 1 ? index + width : null,
    ];
    return neighbors.some(neighbor => neighbor !== null && pixels.readUIntBE(neighbor * 3, 3) === backdrop);
}
