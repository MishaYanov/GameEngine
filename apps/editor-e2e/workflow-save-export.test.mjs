import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {cp, mkdir, readFile, readdir, rename, stat, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const desktop = {
    skip: process.platform === 'win32' && !!packageDirectory
        ? false : 'Set the Windows Editor package and isolated output path',
    timeout: 140_000,
};
const execute = promisify(execFile);
const picker = fileURLToPath(new URL('./native-project-picker.ps1', import.meta.url));
const workshop = fileURLToPath(new URL('../headless/tests/fixtures/primitive-workshop/', import.meta.url));
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const toolbar = 'workspace-toolbar button';
const saveAll = toolbar + '[aria-label="Save All"]';
const animatorPath = 'animations/workshop-bell.animator.json';
const animatorName = 'Ring on Every Visit';
const sceneDraftName = 'Scene Draft Kept for Retry';
const keyboardSaveName = 'Scene Name Saved with Ctrl+S';
const projectMenu = 'button[popovertarget="editor-project-menu"]';
const exportControl = '#editor-project-menu:popover-open .export-trigger';
const floorKey = 'floor-plane';

const readJson = async path => JSON.parse(await readFile(path, 'utf8'));
const diskName = async (sceneFile, key) => (await readJson(sceneFile)).entities.find(entity => entity.key === key)?.name;
const sceneName = name => snapshot + '.then(s => s.document.entities.some(e => e.key === ' +
    JSON.stringify(floorKey) + ' && e.name === ' + JSON.stringify(name) + '))';

async function acceptPicker(pid, root, kind, selection) {
    const args = ['-NoProfile', '-NonInteractive', '-STA', '-File', picker, '-EditorProcessId', String(pid),
        '-EditorExecutable', join(packageDirectory, 'game-engine-editor.exe'), '-Picker', kind,
        '-FixtureRoot', root, '-Selection', selection];
    await execute('powershell.exe', args, {windowsHide: true, timeout: 20_000});
}

async function openWorkshop(view, pid, root, project) {
    await view.resize(1500, 880);
    await view.click('app-project-setup button', {label: 'Open Existing Project…'});
    await acceptPicker(pid, root, 'manifest', join(project, 'project.json'));
    await view.waitFor(snapshot + '.then(s => s.project.name === "Primitive Workshop")', 'the Workshop fixture');
    await view.waitFor('!!document.querySelector("workspace-toolbar")', 'the Editor workspace');
}

async function renameFloor(view, name) {
    await view.click(`scene-entities-panel [role="treeitem"][data-key="${floorKey}"]`);
    const input = 'inspector-panel .name-field input';
    await view.fill(input, name);
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await view.waitFor(sceneName(name), 'the authored object name ' + name);
}

async function openAnimator(view) {
    await view.click('workspace-tabs [role="tab"]', {label: 'Animator'});
    await view.click('[aria-label="Animator assets"] button', {label: animatorPath});
    await view.waitFor('!!document.querySelector("[aria-label=\\"Selected state\\"] input")', 'the Animator entry state');
}

test('Save All writes an independent Animator during a scene conflict and retries the retained scene', desktop, async () => {
    let savedProject;
    let restartRoot;
    await withEditor('save-all-conflict', async ({view, pid, root, project}) => {
        savedProject = project;
        restartRoot = root;
        await cp(workshop, project, {recursive: true, force: false, errorOnExist: true});
        const scenePath = 'scenes/workshop.json';
        const sceneFile = join(project, 'assets', scenePath);
        const animatorFile = join(project, 'assets', animatorPath);
        const original = await readFile(sceneFile);
        await openWorkshop(view, pid, root, project);
        await renameFloor(view, sceneDraftName);
        await openAnimator(view);

        const animatorNameInput = 'editor-animator-workspace [aria-label="Selected state"] input[maxlength="96"]';
        await view.fill(animatorNameInput, animatorName);
        await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
        await view.waitFor('document.querySelector(".animator-save-state")?.textContent.includes("Unsaved Animator")',
            'the unsaved Animator draft');
        assert.notEqual((await readJson(animatorFile)).states[0].name, animatorName);

        const changedOnDisk = Buffer.concat([original, Buffer.from('\n ')]);
        await writeFile(sceneFile, changedOnDisk);
        await view.click(saveAll);
        await view.click('workspace-toolbar .save-summary.save-issue');
        const results = '#workspace-save-results:popover-open';
        const reportContains = value => 'document.querySelector(' + JSON.stringify(results) +
            ')?.textContent.includes(' + JSON.stringify(value) + ')';
        await view.waitFor(reportContains(scenePath + ' · Changed on disk'), 'the scene conflict in the Save All report');
        await view.waitFor(reportContains(animatorPath + ' · Saved'), 'the independent Animator in the Save All report');
        assert.deepEqual(await readFile(sceneFile), changedOnDisk);
        assert.equal(await view.evaluate(sceneName(sceneDraftName)), true);
        assert.equal((await view.invoke('editor_snapshot')).scenes.find(scene => scene.asset_path === scenePath).dirty, true);
        assert.equal((await readJson(animatorFile)).states[0].name, animatorName);

        await view.click(results + ' button', {label: 'Dismiss save results'});
        await writeFile(sceneFile, original);
        await view.click(saveAll);
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty)', 'a successful retry of the retained scene');
        assert.equal(await diskName(sceneFile, floorKey), sceneDraftName);

        await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
        await renameFloor(view, keyboardSaveName);
        await view.click(`scene-entities-panel [role="treeitem"][data-key="${floorKey}"]`);
        await view.key('s', {code: 'KeyS', windowsVirtualKeyCode: 83, modifiers: 2});
        await view.waitFor(snapshot + '.then(s => !s.dirty)', 'Ctrl+S saving the current Scene');
        assert.equal(await diskName(sceneFile, floorKey), keyboardSaveName);
    }, {openSample: false});

    await withEditor('save-all-reopen', async ({view, pid}) => {
        await openWorkshop(view, pid, restartRoot, savedProject);
        await view.waitFor(sceneName(keyboardSaveName), 'the scene after a fresh Editor launch');
        await openAnimator(view);
        await view.waitFor('document.querySelector(".animator-save-state")?.textContent.trim() === "Saved"',
            'the saved Animator after a fresh Editor launch');
        assert.equal(await view.evaluate('document.querySelector(\'[aria-label="Selected state"] input[maxlength="96"]\').value'),
            animatorName);
    }, {openSample: false});
});

test('Project Export Game uses the native folder picker and runs the bundled Player without the source', desktop, () =>
    withEditor('ui-export', async ({view, pid, root}) => {
        const projectName = 'Standalone Editor QA';
        const source = join(root, projectName);
        const destination = join(root, 'exports');
        const exported = join(destination, projectName);
        await mkdir(destination);
        await view.resize(1440, 900);
        await view.click('app-project-setup-preview button:has(svg.first_playable)');
        await view.fill('#project-name', projectName);
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type="submit"]');
        await view.waitFor(snapshot + '.then(s => s.project.name === ' + JSON.stringify(projectName) + ')',
            'the First Playable project');

        await view.click(toolbar, {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Play running');
        await view.waitFor(viewport + '.then(s => s.visible && !s.error && s.draw_calls > 0)', 'the native game frame');
        await view.click(toolbar, {label: 'Pause'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && s.paused)', 'Play paused');
        await view.click(toolbar, {label: 'Resume'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Play resumed');
        await view.click(toolbar, {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'return to Edit');
        assert.equal(stopped.dirty, false);

        await view.click(projectMenu);
        await view.click(exportControl);
        await acceptPicker(pid, root, 'destination', destination);
        await view.waitFor('document.querySelector("editor-project-build .export-status")?.textContent.trim() === "Export ready"',
            'the completed export in the Editor');
        await view.click('editor-project-build .export-status');
        await view.waitFor('document.querySelector("#editor-export-status:popover-open")?.textContent.includes("Run Exported Game")',
            'the completed standalone Player actions');
        assert.deepEqual(await readdir(destination), [projectName]);
        assert.deepEqual(await readFile(join(exported, 'game.exe')),
            await readFile(join(packageDirectory, 'release', 'player', 'game.exe')));
        const manifest = await readJson(join(exported, 'project.json'));
        assert.ok(manifest.game_hud, 'the exported project retains its authored HUD');
        const scene = manifest.scenes.find(item => item.id === manifest.startup_scene_id);
        assert.ok(scene, 'the exported manifest resolves its startup scene');
        assert.deepEqual(await readFile(join(exported, 'assets', scene.asset_path)),
            await readFile(join(source, 'assets', scene.asset_path)));
        assert.equal((await view.invoke('editor_snapshot')).revision, stopped.revision);

        await rename(source, join(root, 'source-unavailable'));
        await assert.rejects(stat(source), {code: 'ENOENT'});
        const env = {
            ...process.env, APPDATA: join(root, 'appdata'), LOCALAPPDATA: join(root, 'local'),
            TEMP: join(root, 'temp'), TMP: join(root, 'temp'), ENGINE_LOG_DIR: join(root, 'logs'),
        };
        const player = await execute(join(exported, 'game.exe'), ['--smoke-test'], {
            cwd: exported, timeout: 90_000, windowsHide: true, env,
        });
        assert.match(player.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    }, {openSample: false}));
