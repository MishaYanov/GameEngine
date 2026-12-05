import assert from 'node:assert/strict';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const desktop = {skip: process.platform !== 'win32' || !packageDirectory, timeout: 120_000};

test('Scene keeps its working area and restores a named dock layout after reload', desktop, () =>
    withEditor('workspace-layout', async ({view, root}) => {
        await view.resize(1440, 900);
        await view.fill('#project-name', 'Layout verification');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type="submit"]');
        const surface = 'document.querySelector("scene-viewport .surface")?.getBoundingClientRect()';
        await view.waitFor(surface + '?.height > 0', 'Scene surface');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && s.draw_calls > 0)',
            'first rendered frame');
        const area = await view.evaluate('(' + surface + ').width * (' + surface + ').height');
        assert.ok(area >= 1440 * 900 * 0.45, 'Scene occupies at least 45% at the default desktop size');
        await view.openAssets();
        const pin = 'button[aria-label="Pin Assets"]';
        const visible = '!!document.querySelector(\'input[aria-label="Search Assets"]\')?.getClientRects().length';
        await view.click(pin);
        await view.click('input[aria-label="Search Hierarchy"]');
        assert.ok(await view.evaluate(visible), 'Pinned Assets stays open while using Hierarchy');
        await view.click(pin);
        await view.click('input[aria-label="Search Hierarchy"]');
        await view.waitFor('!(' + visible + ')', 'temporary Assets closes on return to Hierarchy');
        await view.openAssets();
        await view.click('.layout-trigger');
        await view.click('.dock-options button', {label: 'Swap side panels'});
        await view.waitFor('!!document.querySelector(".workspace-main.reversed")', 'swapped panels');
        await view.fill('input[aria-label="Layout name"]', 'Review');
        await view.waitFor('document.querySelector(".layout-name input").value === "Review"', 'layout name');
        await view.click('.layout-name button');
        await view.waitFor('document.querySelector(".saved-layout button")?.textContent.trim() === "Review"', 'saved layout');
        await view.click('.dock-options button', {label: 'Reset layout'});
        await view.waitFor('!document.querySelector(".workspace-main.reversed")', 'default layout');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_layout_preferences_load").then(p => ' +
            'JSON.stringify(p).includes("Review"))', 'persisted named layout');
        await view.evaluate('location.reload(); true');
        await view.waitFor(surface + '?.height > 0', 'restored workspace');
        await view.click('.layout-trigger');
        await view.click('.saved-layout button', {label: 'Review'});
        await view.waitFor('!!document.querySelector(".workspace-main.reversed") && ' +
            'document.querySelector(".assets-trigger").ariaExpanded === "true"', 'restored docks');
        await view.click('.layout-trigger');
        const title = 'scene-entities-panel .pane-title h2';
        const point = await view.evaluate('(() => {const r = document.querySelector("' + title +
            '").getBoundingClientRect(); return {x:r.x+6, y:r.y+r.height/2}})()');
        for (const clickCount of [1, 2]) {
            for (const type of ['mousePressed', 'mouseReleased']) {
                await view.send('Input.dispatchMouseEvent', {type, button: 'left', clickCount, ...point});
            }
        }
        await view.waitFor('document.querySelector("scene-entities-panel app-drawer").getBoundingClientRect().width > 1300',
            'maximized Hierarchy');
        await view.click('button', {label: 'Restore workspace'});
        await view.waitFor(surface + '?.height > 0', 'visible Scene after restoring');
        await view.key(' ', {code: 'Space', modifiers: 2, windowsVirtualKeyCode: 32});
        await view.waitFor('document.querySelector(".assets-trigger").ariaExpanded === "false"', 'Assets shortcut');
        const start = await view.evaluate('(() => {const r = document.querySelector("' + title +
            '").getBoundingClientRect(); return {x:r.x+6, y:r.y+r.height/2}})()');
        await view.send('Input.dispatchMouseEvent', {type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...start});
        await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', button: 'left', buttons: 1, x: start.x - 18, y: start.y});
        try {
            const target = await view.waitFor(`(() => {
                const rect = document.querySelector('.dock-targets > div')?.getBoundingClientRect();
                return rect && {x: rect.x + 12, y: rect.y + 12};
            })()`, 'left dock target');
            for (const dx of [4, 0]) {
                await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', button: 'left', buttons: 1,
                    x: target.x + dx, y: target.y});
            }
            await view.send('Input.dispatchMouseEvent', {type: 'mouseReleased', button: 'left', ...target});
            await view.waitFor('!document.querySelector(".workspace-main.reversed")', 'Hierarchy docked on the left');
        } finally {
            await view.send('Input.cancelDragging');
        }
        const state = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
        await view.click('button[aria-label="Scene overlays"]');
        await view.waitFor(state + '.then(s => s.settings.hide_overlays)', 'native overlays hidden');
        await view.click('button[aria-label="Scene overlays"]');
        await view.click('editor-view-axes button[aria-label="Look from top"]');
        await view.waitFor('!!document.querySelector("editor-view-axes button[aria-label=\'Look from bottom\']")',
            'top camera with the opposite direction available');
        await view.click('.options-toggle');
        await view.evaluate(`(() => {
            const label = [...document.querySelectorAll('.viewport-options label')]
                .find(item => item.textContent.includes('Fly speed'));
            const select = label.querySelector('select');
            select.value = '4';
            select.dispatchEvent(new Event('change', {bubbles: true}));
            return true;
        })()`);
        await view.waitFor(state + '.then(s => !s.settings.hide_overlays && s.settings.fly_speed === 4)',
            'native fly speed and restored overlays');
    }, {openSample: false}));
