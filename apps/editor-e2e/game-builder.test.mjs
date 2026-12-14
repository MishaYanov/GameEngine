import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {access, mkdir, readFile, readdir, rename} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const enabled = process.platform === 'win32' && Boolean(packageDirectory);
const panel = 'editor-game-builder';
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const snapshot = invoke + '("editor_snapshot")';

test('Painted layout, NPC and objective can be reviewed and committed as one edit',
    {skip: !enabled, timeout: 100_000}, () => withEditor('game-builder-sketch', async ({view, root}) => {
        await view.resize(1440, 900);
        await view.fill('#project-name', 'Painted');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type=submit]');
        const initial = await view.waitFor(snapshot + '.then(s => s.project.name === "Painted" && s)', 'fresh scene');
        await view.click('button[aria-label="Game Builder"]');
        await view.click(panel + ' button:enabled', {label: 'Select all'});
        await view.click(panel + ' input[aria-label="Include Map"] + button');
        await view.waitFor('document.querySelector("editor-builder-step select")', 'Map layout picker');
        await view.evaluate(`(() => {
            const picker = document.querySelector('editor-builder-step select');
            picker.value = 'sketch';
            picker.dispatchEvent(new Event('change', {bubbles:true}));
        })()`);
        await view.click('editor-sketch-grid button', {label:'Rectangle'});
        await view.waitFor('Array.from(document.querySelectorAll("editor-sketch-grid button")).some(b => b.textContent.trim() === "Rectangle" && b.getAttribute("aria-pressed") === "true")', 'rectangle brush');
        const bounds = await view.evaluate(`(() => {
            const grid = document.querySelector('editor-sketch-grid .grid');
            grid.scrollIntoView({block:'center'});
            const {x,y,width,height} = grid.getBoundingClientRect();
            return {x,y,width,height};
        })()`);
        const point = portion => ({x: bounds.x + bounds.width * portion, y: bounds.y + bounds.height * portion});
        await view.send('Input.dispatchMouseEvent', {type:'mousePressed', ...point(.05), button:'left', buttons:1, clickCount:1});
        await view.send('Input.dispatchMouseEvent', {type:'mouseMoved', ...point(.95), button:'left', buttons:1});
        await view.send('Input.dispatchMouseEvent', {type:'mouseReleased', ...point(.95), button:'left', clickCount:1});
        const count = 'document.querySelectorAll(\'editor-sketch-grid [data-cell="f"]\').length';
        await view.waitFor(count + ' === 100', 'a rectangle of 100 floor cells');
        await view.click('editor-sketch-grid button', {label:'Undo'});
        await view.waitFor(count + ' === 0', 'stroke undo');
        await view.click('editor-sketch-grid button', {label:'Redo'});
        await view.waitFor(count + ' === 100', 'stroke redo');
        await view.click(panel + ' button', {label:'Review changes (8)'});
        await view.waitFor('document.querySelector("editor-game-builder .review")', 'review of eight steps');
        assert.equal((await view.invoke('editor_snapshot')).revision, initial.revision);
        await view.click(panel + ' button:enabled', {label:'Apply Changes'});
        const scene = await view.waitFor(snapshot + '.then(s => s.document.bindings.game_builder_npc && s)', 'NPC commit');
        assert.equal(scene.revision, initial.revision + 1);
        assert.ok(scene.document.bindings.game_builder_key && scene.document.bindings.game_builder_door);
        assert.ok(scene.document.entities.length < 20, 'adjacent tiles share generated geometry');
        await view.click(panel + ' button:enabled', {label:'Play Test'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'Playable sketch');
    }, {openSample:false}));

test('Game Builder creates a playable FPS, saves a blueprint and exports a standalone game without authoring files',
    {skip: !enabled, timeout: 150_000}, async () => {
        let installation;
        let evidence;
        const name = 'Quick Courtyard';
        await withEditor('game-builder', async ({view, root}) => {
            evidence = root;
            const action = label => view.click(panel + ' button:enabled', {label});
            await view.resize(1440, 900);
            await view.waitFor('document.getElementById("project-template")?.value === "blank"', 'Blank template');
            await view.fill('#project-name', name);
            await view.fill('#destination', root);
            await view.click('app-project-setup button[type=submit]');
            const fresh = await view.waitFor(snapshot + '.then(s => s.project.name === ' + JSON.stringify(name) + ' && s)',
                'blank authoring project');
            const start = Date.now();
            await view.click('button[aria-label="Game Builder"]');
            await view.waitFor('document.querySelector("editor-game-builder progress")', 'Game Builder readiness');
            await view.capture(join(root, 'setup.png'));
            await action('Build Essentials');
            await view.waitFor('document.querySelector("editor-game-builder .review")', 'setup change preview');
            assert.equal((await view.invoke('editor_snapshot')).revision, fresh.revision, 'preview is read-only');
            await action('Apply Changes');
            const built = await view.waitFor(snapshot + '.then(s => s.revision > ' + fresh.revision + ' && s)', 'setup commit');
            await view.waitFor('document.querySelector("editor-game-builder progress")?.value === 6', 'all 6 essential steps');
            await action('Play Test');
            await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'FPS play session');
            assert.ok(Date.now() - start < 60_000, 'Quick setup takes under one minute');
            await view.click('workspace-toolbar button:enabled', {label: 'Stop'});
            await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Stop Play');
            await view.click('button[aria-label="Game Builder"]');
            await action('Blueprints');
            await view.fill('editor-blueprint-library input[maxlength="128"]', 'Starter room');
            await action('Save as new');
            await view.waitFor('document.querySelector("editor-blueprint-library .entry")', 'saved blueprint');
            await action('Design');
            await action('New');
            await view.fill('editor-design-workspace input[placeholder="village-story"]', 'story');
            await view.fill('editor-design-workspace textarea[rows="7"]', 'The player must reach the courtyard.');
            await action('Save');
            await view.waitFor('document.querySelector("editor-design-workspace")?.innerText.includes("Sharing lets")', 'private design');
            const project = join(root, name);
            assert.equal((await readdir(join(project, 'authoring', 'blueprints'))).length, 1);
            assert.match(await readFile(join(project, 'authoring', 'design', 'story.md'), 'utf8'), /courtyard/);
            const current = await view.invoke('editor_snapshot');
            assert.ok(current.revision >= built.revision);
            const saved = await view.invoke('editor_save_all', {expectedRevision: current.revision});
            assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty));
            const destination = join(root, 'export');
            await mkdir(destination);
            const prepared = await view.evaluate(invoke + '("editor_prepare_project_build", ' +
                JSON.stringify({expectedRevision: saved.revision, destination}) + ').catch(error => ({error: String(error)}))');
            assert.ok(prepared.build_id, prepared.error);
            installation = await view.invoke('editor_finish_project_build', {buildId: prepared.build_id});
            await assert.rejects(access(join(installation.path, 'authoring')), {code: 'ENOENT'});
        }, {openSample: false});

        await rename(join(evidence, name), join(evidence, 'source-unavailable'));
        const cwd = join(evidence, 'independent');
        await mkdir(cwd);
        const result = await promisify(execFile)(join(installation.path, 'game.exe'), ['--smoke-test'], {
            cwd, windowsHide: true, timeout: 45_000,
            env: {...process.env, APPDATA: cwd, LOCALAPPDATA: cwd, ENGINE_LOG_DIR: cwd, TMP: cwd, TEMP: cwd},
        });
        assert.match(result.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    });
