import assert from 'node:assert/strict';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {createHash, randomUUID} from 'node:crypto';
import {join} from 'node:path';
import {execFile} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {copyEditorSample, packageDirectory, withEditor} from './desktop.mjs';

const options = {
    skip: process.platform === 'win32' && packageDirectory
        ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 100_000,
};
const execFileAsync = promisify(execFile);
const ui = 'editor-ui-workspace';
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const saveAll = 'workspace-toolbar button[aria-label="Save All"]';

async function saveDraft(view, path, outcome = 'Saved') {
    await view.click(saveAll);
    const result = JSON.stringify(path + ' · ' + outcome);
    await view.waitFor(`document.querySelector("#workspace-save-results")?.textContent.includes(${result}) &&
        document.querySelector('${saveAll}').disabled === ${outcome === 'Saved'}`, path + ' reported as ' + outcome);
}

async function projectAsset(project, match) {
    const root = join(project, 'assets');
    const {assets} = JSON.parse(await readFile(join(root, 'asset-catalog.json'), 'utf8'));
    const asset = assets.find(match);
    assert.ok(asset, 'saved document is in the project asset catalog');
    const bytes = await readFile(join(root, asset.path));
    assert.equal(asset.fingerprint, createHash('sha256').update(bytes).digest('hex'));
    return {asset, data: JSON.parse(bytes.toString('utf8'))};
}

test('Game UI authoring saves, mounts in native Play, and exports a HUD', options, () =>
    withEditor('game-ui', async ({view, root, project, pid}) => {
        await view.resize(1320, 920);
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'UI Editor'});
        await view.click(ui + ' button', {label: 'New UI Document'});
        await view.click(ui + ' button[aria-label="Add Crosshair"]');
        await view.waitFor('!!document.querySelector("editor-ui-workspace [aria-label=\\"Canvas preview\\"]")',
            'UI canvas');
        await view.click(ui + ' button', {label: 'Save UI Document'});
        await view.click(ui + ' button', {label: 'Assign to screen'});
        const assigned = await view.waitFor(`${invoke}("editor_snapshot").then(s => s.project.game_hud && s)`,
            'HUD assignment');
        await view.click(ui + ' button', {label: 'Save Project'});
        await view.waitFor(`${invoke}("editor_snapshot").then(s => !s.project_dirty)`, 'project saved');
        const manifest = JSON.parse(await readFile(join(project, 'project.json'), 'utf8'));
        assert.equal(manifest.game_hud, assigned.project.game_hud);
        const isHud = asset => asset.id === manifest.game_hud;
        const before = await projectAsset(project, isHud);
        assert.deepEqual(before.data.widgets.map(widget => widget.kind), ['crosshair']);
        await view.click(ui + ' button[aria-label="Add Label"]');
        await view.waitFor(`document.querySelector('workspace-toolbar .save-state')?.textContent.trim() ===
            'Unsaved changes' && !document.querySelector('${saveAll}').disabled`, 'HUD-only edit enables Save All');
        await view.click(ui + ' button[aria-label="Add Button"]');
        await view.waitFor(`!!document.querySelector('editor-ui-workspace .inspector select option[value="pause"]')`,
            'button actions');
        await view.evaluate(`(() => {
            const action = document.querySelector('editor-ui-workspace .inspector select option[value="pause"]').parentElement;
            action.value = 'pause';
            action.dispatchEvent(new Event('change', {bubbles: true}));
        })()`);
        await saveDraft(view, before.asset.path);
        const saved = await projectAsset(project, isHud);
        assert.equal(saved.asset.revision, before.asset.revision + 1);
        assert.deepEqual(saved.data.widgets.map(widget => widget.kind), ['crosshair', 'label', 'button']);
        assert.equal(saved.data.widgets[2].action, 'pause');

        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "play")`, 'Play mode');
        await view.waitFor(`${invoke}("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)`,
            'presented native Game view');
        await view.waitFor(`${invoke}("editor_viewport_editor_state").then(s => s.settings.view === "game")`,
            'native Game view');
        const surface = await gamePointer(pid, 'info');
        await gamePointer(pid, 'click', Math.round(surface.width / 2), Math.round(surface.height / 2));
        await view.waitFor(`${invoke}("editor_snapshot").then(s => s.paused)`, 'Pause from the saved HUD');
        await view.waitFor(`!!document.querySelector('workspace-toolbar button[aria-label="Resume"]')`,
            'toolbar synced to the native Pause');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "edit" && s)`,
            'Stop Play');
        const destination = join(root, 'exports');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {
            expectedRevision: stopped.revision, destination,
        });
        await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const exportRoot = join(destination, manifest.name);
        const exported = JSON.parse(await readFile(join(exportRoot, 'project.json'), 'utf8'));
        assert.equal(exported.game_hud, manifest.game_hud);
        const {asset, data: document} = await projectAsset(exportRoot, isHud);
        assert.equal(asset.kind, 'ui_document');
        assert.deepEqual(document, saved.data);
        assert.equal(document.widgets[0].kind, 'crosshair');
        assert.deepEqual(document.widgets[0].anchor, [0.5, 0.5]);
        assert.deepEqual(document.widgets[0].offset, [0, 0]);
    }));

test('Save All validates a Controls Graph, writes its connections and preserves external edits', options, () =>
    withEditor('controls-graph-save-all', async ({view, project}) => {
        await view.resize(1480, 920);
        const graph = 'editor-control-graph-workspace';
        const path = 'jump.controls.json';
        await view.click('workspace-tabs [role="tab"]', {label: 'Controls Graph'});
        await view.click(graph + ' button', {label: 'New Controls Graph'});
        await view.fill(graph + ' header input', path);
        await view.click(graph + ' [data-add-control-node]');
        await view.evaluate(`document.querySelector('${graph} .field-row select').value = 'jump'`);
        await view.click(graph + ' [data-add-control-node]');
        await saveDraft(view, path, 'Could not save');
        assert.match(await view.evaluate('document.querySelector("#workspace-save-results").textContent'),
            /requires a compatible Button input/);
        await view.evaluate(`(() => {
            const input = document.querySelector('${graph} [aria-label="Selected control node"] select');
            input.selectedIndex = 1;
            input.dispatchEvent(new Event('change', {bubbles: true}));
        })()`);
        await saveDraft(view, path);
        const match = asset => asset.path === path;
        const saved = await projectAsset(project, match);
        assert.equal(saved.asset.kind, 'controls_graph');
        const [action, jump] = saved.data.nodes;
        assert.deepEqual(action.data, {kind: 'action', action: 'jump', value: 'button'});
        assert.deepEqual(jump.data, {kind: 'jump', input: action.id});

        const file = join(project, 'assets', path);
        const original = await readFile(file, 'utf8');
        await writeFile(file, original + '\n');
        await view.click(graph + ' [data-control-node="' + action.id + '"]');
        await view.fill(graph + ' [aria-label="Selected control node"] input', 'custom_jump');
        await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
        await saveDraft(view, path, 'Changed on disk');
        assert.equal(await readFile(file, 'utf8'), original + '\n');
        await writeFile(file, original);
        await saveDraft(view, path);
        const retried = await projectAsset(project, match);
        assert.equal(retried.asset.id, saved.asset.id);
        assert.equal(retried.asset.revision, saved.asset.revision + 1);
        assert.equal(retried.data.nodes[0].data.action, 'custom_jump');
    }));

test('HUD layout tools keep live offsets, child layers, and context actions usable', options, () =>
    withEditor('game-ui-layout', async ({view, root}) => {
        await view.resize(1480, 890);
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'UI Editor'});
        await view.click(ui + ' button', {label: 'New UI Document'});
        await view.click(ui + ' button[aria-label="Add Panel"]');
        await view.click(ui + ' button[aria-label="Add Label"]');
        await view.click(ui + ' button', {label: 'Top'});
        await view.click(ui + ' button', {label: 'Center'});
        await view.waitFor('document.querySelector("editor-ui-workspace .widget.label-widget")', 'child label on canvas');

        const panelRow = ui + ' .hierarchy button[title="panel"]';
        const selectPanel = async () => {
            await view.click(panelRow);
            await view.waitFor('document.querySelector("editor-ui-workspace .hierarchy button[title=panel][aria-pressed=true]")',
                'Panel selected');
        };
        await selectPanel();
        const frontAtCenter = () => view.evaluate(`(() => {
            const {x, y, width, height} = document.querySelector('editor-ui-workspace .widget.label-widget').getBoundingClientRect();
            return document.elementFromPoint(x + width / 2, y + height / 2)?.closest('.widget')?.getAttribute('aria-label');
        })()`);
        assert.equal(await frontAtCenter(), 'Label', 'selecting the parent keeps its child in front');
        await view.evaluate(`(() => {
            const opacity = [...document.querySelectorAll('editor-ui-workspace fieldset label')]
                .find(label => label.textContent.trim() === 'Opacity').querySelector('input');
            opacity.value = '0';
            opacity.dispatchEvent(new Event('change', {bubbles: true}));
            return true;
        })()`);
        await view.waitFor(`(() => {
            const panel = document.querySelector('editor-ui-workspace .widget.panel');
            const label = document.querySelector('editor-ui-workspace .widget.label-widget');
            return getComputedStyle(panel).backgroundColor.endsWith(', 0)') &&
                getComputedStyle(label).color.startsWith('rgb(');
        })()`, 'transparent parent with opaque label');

        const start = await view.evaluate(`(() => {
            const {x, y, width, height} = document.querySelector('editor-ui-workspace .widget.label-widget').getBoundingClientRect();
            return {x: Math.floor(x + width / 2), y: Math.floor(y + height / 2)};
        })()`);
        const end = {x: start.x + 9, y: start.y + 3};
        const offsetInput = 'document.querySelector(\"editor-ui-workspace input[aria-label=\\\"Offset X\\\"]\")';
        await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...start});
        await view.send('Input.dispatchMouseEvent', {
            type: 'mousePressed',
            button: 'left',
            buttons: 1,
            clickCount: 1, ...start
        });
        await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', button: 'left', buttons: 1, ...end});
        const moved = await view.waitFor(offsetInput + '.valueAsNumber > 0 && ' + offsetInput + '.valueAsNumber',
            'Offset X updating while the button is held');
        await view.send('Input.dispatchMouseEvent', {
            type: 'mouseReleased',
            button: 'left',
            buttons: 0,
            clickCount: 1, ...end
        });
        assert.equal(await view.evaluate(offsetInput + '.valueAsNumber'), moved);
        await view.click(ui + ' button', {label: 'Undo'});
        await view.waitFor(offsetInput + '.valueAsNumber === 0', 'the offset undo');

        await selectPanel();
        await view.click(ui + ' button[aria-label="Add Button"]');
        await view.waitFor('document.querySelector("editor-ui-workspace .widget[aria-label=Button]")', 'second child');
        assert.equal(await frontAtCenter(), 'Button');
        await view.click(ui + ' button', {label: 'Send Backward'});
        await view.waitFor(`[...document.querySelectorAll('editor-ui-workspace .widget')].at(-1).getAttribute('aria-label') === 'Label'`,
            'Label returned to the front');
        assert.equal(await frontAtCenter(), 'Label');
        await view.click(ui + ' .hierarchy button[title="label"]', {button: 'right'});
        await view.click('editor-context-menu [role="menuitem"]', {label: 'Delete'});
        await view.waitFor('!document.querySelector("editor-ui-workspace .hierarchy button[title=label]")', 'Label deleted');
        await view.click(ui + ' button', {label: 'Undo'});
        await view.waitFor('document.querySelector("editor-ui-workspace .hierarchy button[title=label]")', 'the deleted label restored');
        await view.capture(join(root, 'ui-child-order.png'));
    }));


test('Native pause and resume wake the Editor before stopping Play from the toolbar', options, () =>
    withEditor('game-ui-revision', async ({view, project, pid}) => {
        await installNativeMenuFixture(project);
        await view.invoke('editor_open_project', {
            manifestPath: join(project, 'project.json'), expectedRevision: null, discardUnsaved: false,
        });
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.querySelector("editor-workspace")', 'project workspace');
        await view.resize(1320, 920);
        await view.click('workspace-toolbar button', {label: 'Play'});
        const started = await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "play" && s)`,
            'Play mode');
        await view.waitFor(`${invoke}("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)`,
            'presented native Game view');
        await view.waitFor(`${invoke}("editor_viewport_editor_state").then(s => s.settings.view === "game")`,
            'native Game view');

        const surface = await gamePointer(pid, 'info');
        const x = Math.round(surface.width / 2);
        const y = Math.round(surface.height / 2);
        for (const [index, paused] of [true, false, true, false].entries()) {
            await gamePointer(pid, 'click', x, y);
            await view.waitFor(`${invoke}("editor_snapshot").then(s => s.paused === ${paused} && s.revision === ${started.revision + index + 1})`,
                paused ? 'native Pause' : 'native Resume');
        }
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "edit" && s)`,
            'first toolbar Stop after native Play revisions');
        assert.equal(stopped.revision, started.revision + 5);

        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(`${invoke}("editor_viewport_editor_state").then(s => s.settings.view === "game")`,
            'native Game view after Stop');
        await gamePointer(pid, 'click', x, y);
        await view.waitFor(`${invoke}("editor_snapshot").then(s => s.paused)`, 'native Pause before Quit');
        const quitOffset = Math.round(Math.min(surface.height, surface.width * 9 / 16) * 240 / 1080);
        await gamePointer(pid, 'click', x, y + quitOffset);
        await view.waitFor(`${invoke}("editor_snapshot").then(s => s.mode === "edit")`, 'native Quit stops Play');
        await view.waitFor(`!![...document.querySelectorAll('workspace-toolbar button')]
            .find(button => (button.getAttribute('aria-label') || button.innerText.trim()) === 'Play')`,
            'toolbar reflects native Quit');
    }, {openSample: false}));

async function installNativeMenuFixture(project) {
    await copyEditorSample(project);
    const manifestPath = join(project, 'project.json');
    const manifest = JSON.parse(await readFile(manifestPath, 'utf8'));
    const root = join(project, 'assets');
    const catalogPath = join(root, 'asset-catalog.json');
    const catalog = JSON.parse(await readFile(catalogPath, 'utf8'));
    const button = (action, offset = 0) => ({
        id: action, label: action, kind: 'button', anchor: [0.5, 0.5], pivot: [0.5, 0.5],
        offset: [0, offset], size: [360, 160], color: [0.24, 0.32, 0.39, 1], text: action, action,
    });
    await mkdir(join(root, 'ui'), {recursive: true});
    for (const {slot, widgets} of [
        {slot: 'game_hud', widgets: [button('pause')]},
        {slot: 'game_pause_ui', widgets: [button('resume'), button('quit', 240)]},
    ]) {
        const id = randomUUID();
        const path = 'ui/' + slot + '.ui.json';
        const raw = Buffer.from(JSON.stringify({schema_version: 1, reference_size: [1920, 1080], widgets}));
        await writeFile(join(root, path), raw);
        catalog.assets.push({
            id, path, kind: 'ui_document', revision: 1, bytes: raw.length,
            fingerprint: createHash('sha256').update(raw).digest('hex'),
        });
        manifest[slot] = id;
    }
    await writeFile(catalogPath, JSON.stringify(catalog));
    await writeFile(manifestPath, JSON.stringify(manifest));
}

async function gamePointer(pid, action, ...positions) {
    const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
    const helper = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
    const {stdout} = await execFileAsync(python, [
        '-B', helper, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action, ...positions.map(String),
    ], {timeout: 5000, windowsHide: true});
    const target = JSON.parse(stdout);
    assert.equal(target.pid, pid);
    assert.equal(target.foreground_unchanged, true);
    return target;
}
