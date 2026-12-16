import assert from 'node:assert/strict';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {dirname, join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {digest, writeEnvironmentAcousticsFixture} from './environment-acoustics-fixture.mjs';

const desktop = process.platform === 'win32' && !!packageDirectory;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const status = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const dialog = 'editor-particle-designer dialog[open]';
const rateField = 'input[data-particle-test-rate]';
const spriteId = 'cdd7caf9-e30a-40bc-a100-6783269aeffd';
const pixels = Buffer.from(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPo6Oj4DwAFzAKYMkOunAAAAABJRU5ErkJggg==',
    'base64',
);

function settings(scene) {
    const emitter = scene.entities.find(entity => entity.key === 'rain');
    return emitter.components.find(component => component.data.kind === 'particle_emitter').data.settings;
}

async function fixture(root) {
    const manifest = await writeEnvironmentAcousticsFixture(join(root, 'project'));
    const assets = join(dirname(manifest), 'assets');
    const scene = join(assets, 'scenes', 'courtyard.json');
    const sprite = join(assets, 'textures', 'test-drop.png');
    const catalogPath = join(assets, 'asset-catalog.json');
    const catalog = JSON.parse(await readFile(catalogPath, 'utf8'));
    const document = JSON.parse(await readFile(scene, 'utf8'));
    settings(document).sprite_asset_id = spriteId;
    catalog.assets.push({
        id: spriteId, path: 'textures/test-drop.png', kind: 'texture',
        revision: 1, bytes: pixels.length, fingerprint: digest(pixels),
    });
    await mkdir(dirname(sprite));
    await Promise.all([
        writeFile(sprite, pixels),
        writeFile(scene, JSON.stringify(document)),
        writeFile(catalogPath, JSON.stringify(catalog)),
    ]);
    return {manifest, scene, sprite};
}

async function openEmitter(view, manifestPath) {
    // Seed the known project before testing selection and edits through the UI.
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.resize(1680, 960);
    await view.waitFor(status + '.then(state => state.visible && !state.error && state.draw_calls > 0)', 'native Scene');
    await view.click('scene-entities-panel [role="treeitem"][data-key="rain"]');
    await view.waitFor(snapshot + '.then(state => state.selection.length === 1 && state.selection[0] === "rain")',
        'rain selected in Hierarchy');
    await view.click('editor-scene-component-inspector button, editor-component-editor button', {label: 'Edit Particles…'});
    await view.waitFor(`(() => {
        const labels = [...document.querySelectorAll('${dialog} label')];
        const rate = labels.find(label => label.firstChild?.textContent.trim() === 'Emission rate (per second)')
            ?.querySelector('input');
        if (!rate) return false;
        rate.dataset.particleTestRate = '';
        return true;
    })()`, 'the emission rate field');
}

test('Particle Designer recovers from an invalid sprite and saves settings across reopen', {
    skip: !desktop, timeout: 110_000,
}, async () => {
    let source;
    await withEditor('particle-workflow', async ({view, root}) => {
        source = await fixture(root);
        const startingBytes = await readFile(source.scene, 'utf8');
        await openEmitter(view, source.manifest);
        const baseline = await view.invoke('editor_viewport_status');
        const toggle = () => view.click(dialog + ' .preview button', {label: 'Preview in Scene'});

        // Simulate an external asset change without invoking any editor write command.
        await writeFile(source.sprite, Buffer.from('changed outside the catalog'));
        await toggle();
        await view.waitFor(`document.querySelector('${dialog} .preview [role="alert"]')
            ?.textContent.includes('changed outside its catalog')`, 'a visible native sprite error');
        await view.waitFor(status + '.then(state => state.visible && !state.error && state.draw_calls > 0)',
            'native Scene remains usable after the preview error');

        await writeFile(source.sprite, pixels);
        await toggle();
        await toggle();
        await view.waitFor(`document.querySelector('${dialog} .preview button[aria-pressed="true"]') &&
            !document.querySelector('${dialog} .preview [role="alert"]')`, 'the restored Scene preview');
        await view.waitFor(status + `.then(state => state.visible && !state.error && state.triangles > ${baseline.triangles})`,
            'native Scene draws particles after recovering the sprite');
        await view.click(dialog + ' .preview button', {label: 'Pause'});
        await view.click(dialog + ' .preview button', {label: 'Play'});
        await view.click(dialog + ' .preview button', {label: 'Restart'});
        assert.equal(await readFile(source.scene, 'utf8'), startingBytes, 'preview controls keep the authored file intact');

        const field = dialog + ' ' + rateField;
        await view.fill(field, '73');
        await view.click(dialog + ' button', {label: 'Close Particle Designer'});
        await view.waitFor('!!document.querySelector("#particle-draft-review")', 'dirty particle settings require review');
        await view.click(dialog + ' button', {label: 'Keep Editing'});
        await view.click(dialog + ' button', {label: 'Save to Disk'});
        await view.waitFor(`document.querySelector('${dialog}')?.textContent.includes('Particle settings saved to disk.')`,
            'the saved particle settings notice');
        const saved = settings(JSON.parse(await readFile(source.scene, 'utf8')));
        assert.equal(saved.rate_per_second, 73);
        assert.equal(saved.seed, settings(JSON.parse(startingBytes)).seed);
        assert.equal(saved.sprite_asset_id, spriteId);

        await view.fill(field, '92');
        await view.click(dialog + ' button', {label: 'Close Particle Designer'});
        await view.click(dialog + ' button', {label: 'Discard and Close'});
        await view.waitFor(`!document.querySelector('${dialog}')`, 'the rejected particle draft closes');
        assert.equal(settings(JSON.parse(await readFile(source.scene, 'utf8'))).rate_per_second, 73);
    }, {openSample: false});

    await withEditor('particle-workflow-reopen', async ({view}) => {
        await openEmitter(view, source.manifest);
        assert.equal(await view.evaluate(`document.querySelector('${dialog} ${rateField}').value`), '73.00');
    }, {openSample: false});
});
