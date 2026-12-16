import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {access, mkdir, readFile, readdir, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';
import {writeNormalMapFixture} from './native-normal-map-fixture.mjs';

const evidenceRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const modal = 'editor-asset-authoring dialog[open]';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const desktop = {
    skip: process.platform !== 'win32' || !packageDirectory || !evidenceRoot ? 'Set a disposable Windows Editor package and output root' : false,
    timeout: 100_000,
};
const readJson = async path => JSON.parse(await readFile(path, 'utf8'));

test('Rust script draft checks report a source-line error and accept a correction without saving', desktop, async () => {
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

test('Play and export compile only attached Rust scripts and reload the corrected asset', desktop, async () => {
    const name = 'Script Isolation';
    let evidence, unused, corrected;
    await withEditor('script-isolation', async ({view, root}) => {
        evidence = root;
        const project = join(root, name);
        await view.resize(1540, 940);
        await view.fill('#project-name', name);
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type=submit]');
        await view.waitFor(snapshot + '.then(s => s.project.name === ' + JSON.stringify(name) + ')', 'blank project');
        await view.click('scene-entities-panel button[aria-label="Create Object"]');
        await view.click('[role="menuitem"]', {label: 'Cube'});
        const key = await view.waitFor(snapshot + '.then(s => s.document.entities.find(e => e.key === s.selection[0] && e.name === "Cube")?.key)',
            'selected Cube');
        await saveAll(view);

        await view.openAssets();
        await view.click('editor-asset-authoring button', {label: 'New Rust Script…'});
        await view.waitFor(`document.querySelector('${modal} textarea')?.value`, 'default script');
        const broken = 'fn broken() { missing_symbol(); }';
        await saveSource(view, broken);
        const script = await scriptAsset(project);
        assert.equal(await readFile(join(project, 'assets', script.path), 'utf8'), broken);
        const artifact = join('assets', 'script-compiled', script.id + '.wasm');
        await playAndStop(view);
        unused = await exportProject(view, join(root, 'unused'));
        await assert.rejects(access(join(unused, artifact)), {code: 'ENOENT'});
        await assert.rejects(access(join(unused, 'assets', script.path)), {code: 'ENOENT'});

        await view.click('scene-entities-panel [role="treeitem"][data-key=' + JSON.stringify(key) + ']');
        await view.click('editor-component-editor .component-add button', {label: 'Add Component'});
        await view.fill('.component-add input[role="combobox"]', 'Script');
        await view.click('[aria-label="Component type results"] [role="option"] > span', {label: 'Script'});
        await view.fill('.component-form input[placeholder="Find a registered script…"]', 'behavior');
        await view.click('[aria-label="Script results"] [role="option"] > span', {label: 'behavior'});
        await view.click('.component-form button', {label: 'Apply Component'});
        await view.waitFor(snapshot + '.then(s => s.dirty)', 'new script attachment');
        const saved = await saveAll(view);
        const binding = await savedScript(project, key);
        assert.equal(binding.settings.script_id, 'asset.' + script.id);
        const beforeFailure = await projectFiles(project);
        await view.click('workspace-toolbar button', {label: 'Play'});
        const diagnostic = await view.waitFor(`(() => {
            const message = document.querySelector('workspace-toolbar [role=alert]')?.textContent;
            return message?.includes('missing_symbol') && message;
        })()`,
            'the attached script blocks Play with the compile diagnostic');
        assert.match(diagnostic, /behavior\.rs:1:/);
        assert.equal((await view.invoke('editor_snapshot')).mode, 'edit');
        const destination = join(root, 'attached');
        await mkdir(destination);
        const error = await view.evaluate('window.__TAURI_INTERNALS__.invoke("editor_prepare_project_build", ' +
            JSON.stringify({destination, expectedRevision: saved.revision}) + ').then(() => null, error => String(error))');
        assert.match(error ?? '', /missing_symbol/);
        assert.match(error, /behavior\.rs:1:/);
        assert.deepEqual(await readdir(destination), []);
        assert.deepEqual(await projectFiles(project), beforeFailure);

        await view.openAssets();
        await view.fill('input[aria-label="Search Assets"]', script.path);
        await view.click('.asset-file button[data-asset-id=' + JSON.stringify(script.id) + ']');
        await view.click('editor-asset-authoring button', {label: 'Edit Rust Script…'});
        const source = `// engine-script {"write_owner_transform":true}
use engine_script_sdk::{Context, Script};
#[derive(Default)]
struct Behavior;
impl Script for Behavior {
    fn on_start(&mut self, context: &mut Context<'_>) {
        context.set_local_position([0.5, 0.25, 0.0]);
    }
}
engine_script_sdk::export_script!(Behavior);`;
        await saveSource(view, source);
        const fixed = await scriptAsset(project);
        assert.equal(fixed.id, script.id);
        assert.equal(fixed.revision, script.revision + 1);
        await playAndStop(view, key);
        corrected = await exportProject(view, destination);
        assert.deepEqual(await savedScript(corrected, key), binding);
        assert.equal(await readFile(join(corrected, 'assets', script.path), 'utf8'), source);
        assert.equal((await readFile(join(corrected, artifact))).subarray(0, 4).toString('hex'), '0061736d');
    }, {openSample: false});

    await rename(join(evidence, name), join(evidence, 'source-unavailable'));
    for (const [label, installation] of [['unused', unused], ['corrected', corrected]]) {
        const cwd = join(evidence, 'run-' + label);
        await mkdir(cwd);
        const {stdout} = await promisify(execFile)(join(installation, 'game.exe'), ['--smoke-test'], {
            cwd, timeout: 45_000, windowsHide: true,
            env: {...process.env, APPDATA: cwd, LOCALAPPDATA: cwd, ENGINE_LOG_DIR: cwd, TMP: cwd, TEMP: cwd},
        });
        assert.match(stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    }
});

async function saveSource(view, text) {
    await view.fill(modal + ' textarea', text);
    await view.click(modal + ' button', {label: 'Apply Asset Operation'});
    await view.waitFor(`!document.querySelector('${modal}') && document.querySelector('editor-asset-authoring')?.textContent.includes('Rust script saved.')`,
        'saved Rust script');
}

async function scriptAsset(project) {
    const {assets} = await readJson(join(project, 'assets', 'asset-catalog.json'));
    const script = assets.find(asset => asset.path === 'behavior.rs');
    assert.equal(script?.kind, 'rust_script');
    return script;
}

async function savedScript(project, key) {
    const manifest = await readJson(join(project, 'project.json'));
    const startup = manifest.scenes.find(scene => scene.id === manifest.startup_scene_id);
    const {entities} = await readJson(join(project, 'assets', startup.asset_path));
    return entities.find(entity => entity.key === key).components.find(c => c.enabled && c.data.kind === 'script').data;
}

async function saveAll(view) {
    await view.click('workspace-toolbar button[aria-label="Save All"]');
    return view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved scene');
}

async function playAndStop(view, movedKey) {
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'running Play');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state").then(s => s.settings.view === "game")',
        'Game viewport');
    await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
        'native Game frame');
    if (movedKey) {
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_runtime_inspect", {offset: 0, limit: 1}).then(s => s.tick >= 2)',
            'script startup hook');
        await view.click('workspace-toolbar button', {label: 'Pause'});
        const paused = await view.waitFor(snapshot + '.then(s => s.paused && s)', 'paused Play');
        const scope = await view.invoke('editor_authoring_scope');
        const review = await view.invoke('editor_review_play_transforms', {
            expectedGeneration: scope.workspace_generation, expectedRevision: paused.revision,
        });
        const motion = review.changes.find(change => change.key === movedKey);
        assert.deepEqual(motion?.after.position, [0.5, 0.25, 0]);
    }
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'unchanged scene after Play');
}

async function exportProject(view, destination) {
    await mkdir(destination, {recursive: true});
    const {revision} = await view.invoke('editor_snapshot');
    const build = await view.invoke('editor_prepare_project_build', {destination, expectedRevision: revision});
    return (await view.invoke('editor_finish_project_build', {buildId: build.build_id})).path;
}

async function projectFiles(project) {
    const assets = join(project, 'assets');
    const entries = await readdir(assets, {withFileTypes: true, recursive: true});
    const files = entries.filter(entry => entry.isFile()).map(entry => join(entry.parentPath, entry.name));
    files.push(join(project, 'project.json'));
    const hashes = await Promise.all(files.sort().map(async path =>
        [path, createHash('sha256').update(await readFile(path)).digest('hex')]));
    return Object.fromEntries(hashes);
}
