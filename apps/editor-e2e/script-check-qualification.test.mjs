import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile, readdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {writeNormalMapFixture} from './native-normal-map-fixture.mjs';

const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const modal = 'editor-asset-authoring dialog[open]';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';

test('Rust script draft checks report a source-line error and accept a correction without saving', {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 100_000,
}, async () => {
    await withEditor('script-draft-check', async ({view, root}) => {
        const project = join(root, 'source');
        const manifestPath = await writeNormalMapFixture(project);
        await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-asset-authoring")', 'asset authoring controls');
        await view.openAssets();
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_assets").then(() => true)', 'asset catalog loaded');
        const before = await projectFiles(project);
        const context = await view.invoke('editor_snapshot');
        await view.click('editor-asset-authoring button', {label: 'New Rust Script…'});
        const source = `${modal} textarea`;
        const correctSource = await view.waitFor(`document.querySelector('${source}')?.value`, 'new Rust script template');
        await view.fill(source, 'fn broken() { missing_symbol(); }');
        await view.click(`${modal} button`, {label: 'Check Script'});
        const diagnostic = await view.waitFor(`(() => {
            const alert = document.querySelector('${modal} [role="alert"]')?.textContent ?? '';
            return alert.includes('behavior.rs:1') && alert.includes('missing_symbol') && alert;
        })()`, 'compiler diagnostic with the draft path and source line');
        await view.fill(source, correctSource);
        await view.click(`${modal} button`, {label: 'Check Script'});
        const checked = await view.waitFor(`(() => {
            const statuses = [...document.querySelectorAll('${modal} [role="status"]')];
            return statuses.map(node => node.textContent.trim()).find(text => text.startsWith('Script checked'));
        })()`, 'successful script compile and runtime ABI check');
        assert.equal(await view.evaluate(snapshot + '.then(s => s.mode === "edit" && !s.dirty && s.revision === ' +
            JSON.stringify(context.revision) + ')'), true);
        assert.deepEqual(await projectFiles(project), before, 'checking does not write source, catalog, manifest, or scene');
        await writeFile(join(root, 'script-draft-check-report.json'), JSON.stringify({diagnostic, checked, files: before}, null, 2) + '\n');
    }, {openSample: false});
});

async function projectFiles(project) {
    const assets = join(project, 'assets');
    const entries = await readdir(assets, {withFileTypes: true, recursive: true});
    const files = entries.filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name));
    files.push(join(project, 'project.json'));
    const hashes = await Promise.all(files.sort().map(async path =>
        [path, createHash('sha256').update(await readFile(path)).digest('hex')]));
    return Object.fromEntries(hashes);
}
