import assert from 'node:assert/strict';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const desktop = {skip: process.platform !== 'win32' || !packageDirectory, timeout: 120_000};
const camera = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';

async function choose(view, query) {
    await view.click('workspace-toolbar button[aria-label="Commands"]');
    await view.fill('editor-command-palette input[role="combobox"]', query);
    await view.waitFor('!!document.querySelector("editor-command-palette [role=option]")', query);
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13, text: '\r'});
    await view.waitFor('!document.querySelector("editor-command-palette dialog[open]")', 'search closed');
}

test('Search reveals assets and recalls a named native Scene camera after reload', desktop, () =>
    withEditor('workspace-search', async ({view, root}) => {
        await view.resize(1440, 900);
        await view.fill('#project-name', 'Navigation verification');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type="submit"]');
        await view.waitFor('!!document.querySelector("scene-viewport .surface")', 'Scene workspace');
        await view.waitFor(camera + '.then(state => !!state.bookmark)', 'native Scene camera');
        const snapshot = await view.invoke('editor_snapshot');
        const scene = snapshot.scenes.find(item => item.id === snapshot.active_scene_id);
        await choose(view, 'asset:' + scene.asset_path);
        await view.waitFor('document.querySelector(".asset-file button.selected")?.parentElement.title === ' +
            JSON.stringify(scene.asset_path), 'the selected scene asset');
        await view.click('.assets-trigger');
        await view.click('.options-toggle');
        await view.fill('input[aria-label="Bookmark name"]', 'North gallery');
        const saved = (await view.invoke('editor_viewport_editor_state')).bookmark;
        await view.click('editor-view-bookmarks button', {label: 'Save view'});
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_layout_preferences_load").then(p => ' +
            'JSON.stringify(p).includes("North gallery"))', 'saved view preference');
        await view.evaluate('location.reload(); true');
        await view.waitFor('!!document.querySelector("scene-viewport .surface")', 'reloaded workspace');
        await view.waitFor(camera + '.then(state => !!state.bookmark)', 'restored Scene context');
        const moved = await view.invoke('editor_viewport_action', {action: {type: 'orient', orientation: 'top'}});
        assert.notDeepEqual(moved.bookmark, saved);
        await choose(view, 'bookmark:North gallery');
        await view.waitFor(camera + '.then(state => state.bookmark?.projection === ' +
            JSON.stringify(saved.projection) + ')', 'restored projection');
        assert.deepEqual((await view.invoke('editor_viewport_editor_state')).bookmark, saved);
        assert.equal((await view.invoke('editor_snapshot')).revision, snapshot.revision);

        await choose(view, 'add a box');
        await view.waitFor('document.querySelector("inspector-panel .object-identity h3")?.textContent.trim() === "Cube"',
            'created object');
        const cube = (await view.invoke('editor_snapshot')).selection[0];
        await view.invoke('editor_viewport_action', {action: {type: 'zoom', factor: 2}});
        const prior = (await view.invoke('editor_viewport_editor_state')).camera_distance;
        await choose(view, 'object:' + cube);
        await view.waitFor(camera + '.then(state => state.camera_distance !== ' + prior + ')', 'object framed');
        assert.deepEqual((await view.invoke('editor_snapshot')).selection, [cube]);
        await choose(view, 'settings:performance');
        await view.waitFor('!!document.querySelector("editor-performance-panel")', 'performance panel');

    }, {openSample: false}));
