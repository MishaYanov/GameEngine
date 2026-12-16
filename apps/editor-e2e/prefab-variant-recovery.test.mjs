import assert from 'node:assert/strict';
import {createHash, randomUUID} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const source = 'prefabs/recovery-variant.json';
const base = 'prefabs/recovery-base.json';
const panel = 'editor-prop-variant-recovery';
const prop = 'editor-prop-workspace';

test('Prop variant recovery reassigns a missing source key and saves only the variant', {
    skip: process.platform !== 'win32' || !packageDirectory ? 'Requires packaged Windows Editor' : false,
    timeout: 105_000,
}, async () => {
    await withEditor('prefab-variant-recovery', async ({view, root}) => {
        const {manifest, assets} = await fixture(root);
        const baseBefore = await readFile(join(assets, base));
        const variantBefore = await readFile(join(assets, source));
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Variant Recovery")',
            'the variant recovery fixture');
        await openVariant(view);
        await view.waitFor(`document.querySelector('${panel} [role="alert"]')?.innerText.includes('removed-object')`,
            'the missing inherited target reported in the Prop workspace');
        await view.fill(`${panel} input[role="combobox"]`, 'replacement');
        await view.click(`${panel} [role="option"]`, {label: 'Replacement · replacement'});
        await view.click(`${panel} button`, {label: 'Reassign Override'});
        const hasRepairs = `document.querySelector('${prop}')?.innerText.includes('Recovered name') &&
            document.querySelector('${prop}')?.innerText.includes('Independent override') && !document.querySelector('${panel}')`;
        await view.waitFor(hasRepairs, 'the recovered draft with the independent override retained');
        assert.deepEqual(await readFile(join(assets, source)), variantBefore);
        await view.click(`${prop} button`, {label: 'Save Prop'});
        await view.waitFor(`!document.querySelector('${prop}')?.innerText.includes('Unsaved Prop changes')`, 'the recovered child draft saved');
        const saved = JSON.parse(await readFile(join(assets, source), 'utf8'));
        assert.deepEqual(saved.overrides.map(entry => [entry.target.source_entity, entry.value.value]),
            [['replacement', 'Recovered name'], ['root', 'Independent override']]);
        assert.deepEqual(await readFile(join(assets, base)), baseBefore);
        await view.click(`${prop} button`, {label: 'Close Prop'});
        await openVariant(view);
        await view.waitFor(hasRepairs, 'the repaired asset reopened without recovery');
    }, {openSample: false});
});

async function openVariant(view) {
    await view.openAssets();
    await view.click('editor-assets-panel button', {label: 'Entire project'});
    await view.click(`editor-assets-panel li[title="${source}"] > button`);
    await view.click('editor-prefab-authoring button', {label: 'Edit Prop Source…'});
}

async function fixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['prefabs', 'scenes'].map(folder => mkdir(join(assets, folder), {recursive: true})));
    const manifest = join(root, 'project.json');
    const rootId = randomUUID(), variantId = randomUUID();
    const child = (key, name, parent = null) => ({key, name, parent, active: true, components: [],
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}});
    const baseJson = JSON.stringify({schema_version: 1, entities: [child('root', 'Base root'), child('replacement', 'Replacement', 'root')],
        gameplay: null, reference_slots: {}});
    const override = (source_entity, value) => ({target: {source_entity, property: {kind: 'name'}}, value: {kind: 'name', value}});
    const variantJson = JSON.stringify({schema_version: 1, base_asset_id: rootId,
        overrides: [override('removed-object', 'Recovered name'), override('root', 'Independent override')]});
    const entry = (id, path, content, dependencies) => ({id, path, kind: 'prefab', revision: 1,
        fingerprint: createHash('sha256').update(content).digest('hex'), bytes: Buffer.byteLength(content), dependencies});
    const camera = {position: [3, 5, 9], pitch: -.43, yaw: .25, vertical_fov: .87, near: .1, far: 55};
    await Promise.all([
        writeFile(join(assets, base), baseJson),
        writeFile(join(assets, source), variantJson),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1,
            assets: [entry(rootId, base, baseJson, []), entry(variantId, source, variantJson, [rootId])]})),
        writeFile(join(assets, 'scenes/main.json'), JSON.stringify({schema_version: 1, entities: [], camera, bindings: {}})),
        writeFile(manifest, JSON.stringify({schema_version: 1, name: 'Variant Recovery', startup_scene_id: 'main',
            scenes: [{id: 'main', asset_path: 'scenes/main.json'}]})),
    ]);
    return {manifest, assets};
}
