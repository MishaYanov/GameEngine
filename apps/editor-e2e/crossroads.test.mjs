import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, readFile, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const skip = process.platform !== 'win32' || !packageDirectory;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const plan = 'editor-project-plan';
const checks = plan + ' editor-gameplay-checks';

async function selectDocument(view, id, total, done) {
    // A map starter can have the same id as a document, including "crossroads".
    const field = 'Array.from(document.querySelectorAll("editor-project-plan label"))' +
        '.find(label => label.firstChild?.textContent.trim() === "Design document")' +
        '?.querySelector("select:has(option[value=' + id + '])")';
    await view.waitFor(field + '?.matches(":enabled")', id + ' design document');
    await view.evaluate(`(() => {
        const field = ${field};
        field.value = ${JSON.stringify(id)};
        field.dispatchEvent(new Event('change', {bubbles:true}));
        return true;
    })()`);
    const progress = 'document.querySelector("editor-project-plan .tasks progress")';
    await view.waitFor(progress + '?.max === ' + total + ' && ' + progress + '.value === ' + done, id + ' progress');
    const tasks = await view.evaluate(`Array.from(document.querySelectorAll("editor-project-plan .task"), task => ({
        title: task.querySelector('summary').textContent.trim(),
        state: task.querySelector('summary span').textContent.trim(),
        links: task.querySelector('.links').textContent,
        text: task.textContent,
    }))`);
    assert.equal(tasks.length, total);
    return tasks;
}

test('Crossroads validates game and story tasks, plays the expedition and runs the exported Player offline', {skip, timeout: 180_000}, async () => {
    let path;
    await withEditor('crossroads', async ({view, root}) => {
        path = root;
        await view.resize(1440, 900);
        await view.click('app-project-setup-preview button:has(svg.crossroads)');
        await view.waitFor('document.querySelector("#project-template").value === "crossroads"', 'Crossroads template');
        await view.fill('#project-name', 'Crossroads');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type=submit]');
        await view.waitFor('document.querySelector("editor-workspace")', 'Crossroads workspace');
        const initial = await view.invoke('editor_snapshot');
        assert.equal(initial.project.name, 'Crossroads');
        const project = join(root, 'Crossroads');
        assert.equal(JSON.parse(await readFile(join(project, 'project.json'), 'utf8')).gameplay_module, 'expedition');
        const keys = new Set(initial.document.entities.map(entity => entity.key));
        for (const binding of ['keeper', 'timber', 'oil', 'herbs', 'beacon', 'camp', 'ranger', 'deer']) {
            assert.ok(keys.has(initial.document.bindings[binding]), 'Missing actor for ' + binding);
        }
        const documents = () => Promise.all(['crossroads', 'story'].map(id =>
            readFile(join(project, 'authoring', 'design', id + '.md'), 'utf8')));
        const before = await documents();

        await view.click('button[aria-label="Agent"]');
        await view.click(plan + ' button.toggle');
        const game = await selectDocument(view, 'crossroads', 5, 1);
        assert.ok(game.some(task => task.state === 'Check' && task.title.includes('Test the controls')));
        assert.ok(game.some(task => task.text.includes('Needs Test the controls')));
        assert.ok(game.some(task => task.links.includes('check:expedition')));
        await view.click(plan + ' .task[open] button:enabled', {label: 'Run gameplay checks'});
        await view.waitFor('document.querySelector("editor-project-plan editor-gameplay-checks [role=status]")?.textContent.includes("passed")',
            'completed gameplay checks');
        const passed = await view.evaluate('Array.from(document.querySelectorAll("editor-project-plan .check strong"), el => el.textContent.trim())');
        for (const name of ['Movement', 'Jump', 'Expedition']) assert.ok(passed.includes('Pass · ' + name), passed.join(', '));
        await view.waitFor('document.querySelector("editor-project-plan .task[open] button:enabled")?.textContent.trim() === "Mark complete"',
            'controls ready for manual review');
        assert.equal(await view.evaluate('document.querySelector("editor-project-plan .tasks progress").value'), 1,
            'Passing automated checks must leave manual acceptance to the author');
        await view.evaluate('document.querySelector("' + checks + '").scrollIntoView({block:"end"}); true');
        await view.capture(join(root, 'checks.png'));

        const story = await selectDocument(view, 'story', 3, 0);
        assert.ok(story.some(task => task.links.includes('✓ binding:keeper')));
        assert.ok(story.some(task => task.links.includes('✓ binding:ranger')));
        assert.ok(story.some(task => task.links.includes('✓ check:expedition')));
        await view.evaluate('document.querySelector("editor-project-plan .tasks").scrollIntoView({block:"center"}); true');
        await view.capture(join(root, 'story.png'));
        const reviewed = await view.invoke('editor_snapshot');
        assert.equal(reviewed.mode, 'edit');
        assert.equal(reviewed.revision, initial.revision);
        assert.deepEqual(reviewed.document, initial.document);

        await view.click('workspace-toolbar button:enabled', {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'Crossroads Play');
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error)', 'native Game view');
        await view.click('workspace-toolbar button:enabled', {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Stop Play');
        assert.deepEqual(stopped.document, initial.document);
        await view.click('button[aria-label="Game Builder"]');
        await view.click('editor-game-builder button:enabled', {label: 'Expedition'});
        const settings = 'editor-expedition-settings';
        await view.waitFor('document.querySelectorAll("[data-expedition-role]").length === 8', 'all eight actor pickers');
        await view.fill(settings + ' input[inputmode="numeric"]', '240');
        await view.click(settings + ' button:enabled', {label: 'Apply settings'});
        const edited = await view.waitFor(snapshot + '.then(s => s.project.gameplay_settings?.day_seconds === 240 && s)', 'updated day length');
        assert.deepEqual(edited.document, stopped.document);
        assert.deepEqual(edited.project.input_profile, initial.project.input_profile);
        await view.capture(join(root, 'expedition.png'));
        await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
        await view.click('workspace-toolbar button:enabled', {label: 'Undo'});
        const restored = await view.waitFor(snapshot + '.then(s => s.revision > ' + edited.revision + ' && s)', 'undo expedition settings');
        assert.deepEqual(restored.project, initial.project);
        const saved = await view.invoke('editor_save_all', {expectedRevision: restored.revision});
        const destination = join(root, 'out');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {destination, expectedRevision: saved.revision});
        await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual(await documents(), before, 'Play and export must preserve the editable checklists');

        const catalog = JSON.parse(await readFile(join(project, 'assets', 'asset-catalog.json'), 'utf8'));
        const landscape = catalog.assets.filter(asset => ['terrain_tile', 'water_recipe'].includes(asset.kind));
        assert.ok(landscape.some(asset => asset.kind === 'terrain_tile'));
        assert.ok(landscape.some(asset => asset.kind === 'water_recipe'));
        await view.openAssets();
        await view.click('.asset-scopes button', {label: 'Used in Scene'});
        await view.waitFor(`(() => {
            const ids = new Set(Array.from(document.querySelectorAll('.asset-file button[data-asset-id]'),
                button => button.dataset.assetId));
            return ${JSON.stringify(landscape.map(asset => asset.id))}.every(id => ids.has(id));
        })()`, 'all Crossroads terrain and river assets in Used in Scene');
    }, {openSample: false});

    // Keep the original project distributable while proving the Player has no source dependency.
    await rename(join(path, 'Crossroads'), join(path, 'source-offline'));
    const cwd = join(path, 'independent');
    await mkdir(cwd);
    const player = join(path, 'out', 'Crossroads', 'game.exe');
    const result = await promisify(execFile)(player, ['--smoke-test'], {
        cwd, windowsHide: true, timeout: 90_000,
        env: {...process.env, APPDATA: cwd, LOCALAPPDATA: cwd, TEMP: cwd, TMP: cwd, ENGINE_LOG_DIR: cwd},
    });
    await writeFile(join(path, 'smoke.txt'), result.stdout + result.stderr);
    assert.match(result.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    assert.match(result.stdout, /EXPEDITION_CHECKPOINT_OK/);
});
