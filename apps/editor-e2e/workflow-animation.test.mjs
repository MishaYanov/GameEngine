import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {cp, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {focusNativeEditor, packageDirectory, withEditor} from './desktop.mjs';

const fixture = fileURLToPath(new URL('../headless/tests/fixtures/primitive-workshop/', import.meta.url));
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);
const clipPath = 'animations/workshop-bell.clip.json';
const graphPath = 'animations/workshop-bell.animator.json';
const timeline = '[aria-label="Clip timeline"]';
const animator = '[aria-label="Animator"]';
const runtime = 'editor-runtime-inspector';
const tabs = 'workspace-tabs [role="tab"]';
const playhead = timeline + ' .navigation input[type="number"]';
const rulerKey = at => timeline + ' [aria-label="Rotation · Bell Visual key at ' + at + ' ms"]';
const options = {skip: process.platform !== 'win32' || !packageDirectory, timeout: 120_000};
const quoted = value => JSON.stringify(value);
const element = selector => 'document.querySelector(' + quoted(selector) + ')';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const file = (project, path) => join(project, 'assets', path);

async function copyAnimationFixture(project) {
    await cp(fixture, project, {recursive: true});
    const sceneFile = file(project, 'scenes/workshop.json');
    const scene = JSON.parse(await readFile(sceneFile, 'utf8'));
    // Keep the stock camera and animated actor without the workshop's scripted gate.
    const actors = new Set(['floor-plane', 'floor-box', 'player', 'player-visual', 'camera', 'workshop-bell', 'workshop-bell-visual']);
    scene.entities = scene.entities.filter(entity => actors.has(entity.key));
    assert.equal(scene.entities.length, actors.size, 'all animation fixture actors exist');
    await writeFile(sceneFile, JSON.stringify(scene, null, 2) + '\n');
}

async function openWorkshop(view, project) {
    await view.invoke('editor_open_project', {
        manifestPath: join(project, 'project.json'), expectedRevision: null, discardUnsaved: false,
    });
    await view.evaluate('location.replace("/editor"); true');
    await view.resize(1440, 900);
    await view.waitFor(`${element('editor-workspace')} && document.body.innerText.includes("Primitive Workshop")`,
        'the disposable workshop');
}

async function openTimeline(view) {
    await view.click(tabs, {label: 'Animation'});
    await view.click('editor-animation-workspace button', {label: 'Authored Clips'});
    await view.click('editor-authored-clip-editor input[placeholder="Find a saved clip…"]');
    await view.waitFor(`${element('[role="option"][aria-selected="true"] > span')}?.textContent.trim() === ${quoted(clipPath)}`,
        'the registered Workshop Bell clip');
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await view.waitFor(`${element(timeline + ' header h3')}?.textContent.includes("Workshop Bell Swing")`,
        'the saved clip timeline');
    await view.waitFor(`!!${element(timeline + ' .ruler-key')}`, 'the keyframe ruler');
}

async function dragKey(view, at, target, duration) {
    const coords = await view.waitFor(`(() => {
        const button = ${element(rulerKey(at))};
        if (!button || button.disabled) return false;
        button.scrollIntoView({block: 'nearest', inline: 'nearest'});
        const rect = button.getBoundingClientRect();
        const x = rect.x + rect.width / 2;
        const y = rect.y + rect.height / 2;
        if (!button.contains(document.elementFromPoint(x, y))) return false;
        return {x, y, endX: x + button.parentElement.getBoundingClientRect().width * (${target} - ${at}) / ${duration}};
    })()`, 'the draggable rotation key');
    const start = {x: coords.x, y: coords.y};
    const end = {x: coords.endX, y: coords.y};
    await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', ...start});
    await view.send('Input.dispatchMouseEvent', {type: 'mousePressed', button: 'left', buttons: 1, clickCount: 1, ...start});
    try {
        await view.send('Input.dispatchMouseEvent', {type: 'mouseMoved', button: 'left', buttons: 1, ...end});
    } finally {
        await view.send('Input.dispatchMouseEvent', {type: 'mouseReleased', button: 'left', buttons: 0, clickCount: 1, ...end});
    }
    await view.waitFor(`!!${element(rulerKey(target))}`, 'the dragged key at ' + target + ' ms');
}

function waitForTimelineClean(view) {
    return view.waitFor(`${element(timeline + ' header')} &&
        !${element(timeline + ' header')}.textContent.includes("Unsaved changes")`, 'the clean Timeline');
}

test('Animation edits, previews, saves, and reopens an authored clip', options, () =>
    verifyClipRoundTrip(async (view, pid) => {
        const pointer = action => execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
            '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action,
        ], {windowsHide: true, timeout: 12_000});
        await focusNativeEditor(view, () => pointer('menu-focus'));
        await pointer('save-clip');
    }));

test('Save Timeline preserves key IDs, markers and the catalog fingerprint across reopen', options, () =>
    verifyClipRoundTrip(view => view.click(timeline + ' button', {label: 'Save Timeline'})));

async function verifyClipRoundTrip(save) {
    let source;
    let persisted;
    await withEditor('animation-authoring', async ({view, project, pid}) => {
        source = project;
        await copyAnimationFixture(source);
        await openWorkshop(view, source);
        await openTimeline(view);
        const original = await readFile(file(source, clipPath), 'utf8');
        const before = JSON.parse(original);
        const beforeAsset = (await view.invoke('editor_animation_clips')).find(asset => asset.path === clipPath);
        await view.click(rulerKey(260));
        const zAxis = timeline + ' .toolbar label:nth-child(3) input[step="any"]';
        const flipped = -before.tracks[0].track.keys[1].value[2];
        await view.fill(zAxis, String(flipped));
        await view.click(timeline + ' button', {label: 'Apply Key Value'});
        await view.waitFor(`${element(timeline + ' header')}?.textContent.includes("Unsaved changes")`, 'the changed key value');
        await dragKey(view, 260, 320, before.duration_ticks);
        await view.click(timeline + ' button', {label: 'Undo Key Edit'});
        await view.waitFor(`!!${element(rulerKey(260))}`, 'undo returns the key to 260 ms');
        await view.click(timeline + ' button', {label: 'Redo Key Edit'});
        await view.waitFor(`!!${element(rulerKey(320))}`, 'redo restores the key at 320 ms');
        assert.equal(await readFile(file(source, clipPath), 'utf8'), original);

        await view.fill(playhead, '120');
        await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
        await view.waitFor(`${element(playhead)}?.valueAsNumber === 120`, 'the timeline scrubbed to 120 ms');
        await view.click(timeline + ' button', {label: 'Play Clip'});
        await view.waitFor(`${element(playhead)}?.valueAsNumber > 120`, 'the isolated clip preview is advancing');
        await view.waitFor(`${element(playhead)}?.valueAsNumber === ${before.duration_ticks}`, 'playback reaches the last frame');

        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status").then(s => s.visible && !s.error && s.draw_calls > 0)',
            'the native Animation viewport');
        await save(view, pid);
        await waitForTimelineClean(view);
        persisted = await readFile(file(source, clipPath), 'utf8');
        const clip = JSON.parse(persisted);
        assert.equal(clip.schema_version, 1);
        assert.deepEqual(clip.markers, before.markers);
        const key = clip.tracks[0].track.keys.find(item => item.id === 'bell-key-1');
        assert.equal(key?.at, 320);
        assert.ok(Math.abs(key.value[2] - flipped) < 1e-6, 'the normalized quaternion survives saving');
        const afterAsset = (await view.invoke('editor_animation_clips')).find(asset => asset.path === clipPath);
        assert.ok(beforeAsset?.asset_id);
        assert.equal(afterAsset?.asset_id, beforeAsset.asset_id);
        assert.equal(afterAsset.fingerprint, createHash('sha256').update(persisted).digest('hex'));
        assert.notEqual(afterAsset.fingerprint, beforeAsset.fingerprint);
    }, {openSample: false});

    await withEditor('animation-reopen', async ({view}) => {
        await openWorkshop(view, source);
        await openTimeline(view);
        await view.click(rulerKey(320));
        const expected = JSON.parse(persisted).tracks[0].track.keys.find(key => key.at === 320).value[2];
        const z = element(timeline + ' .toolbar label:nth-child(3) input[step="any"]');
        await view.waitFor(`Math.abs(${z}?.valueAsNumber - ${expected}) < 1e-6`,
            'the restored keyframe value in the Timeline');
        assert.equal(await readFile(file(source, clipPath), 'utf8'), persisted);
        const reopened = (await view.invoke('editor_animation_clips')).find(asset => asset.path === clipPath);
        assert.equal(reopened?.fingerprint, createHash('sha256').update(persisted).digest('hex'));
    }, {openSample: false});
}

test('Animator rebinds a changed clip and follows a live transition', options, () =>
    withEditor('animator-authoring', async ({view, project}) => {
        await copyAnimationFixture(project);
        await openWorkshop(view, project);
        const graphFile = file(project, graphPath);
        const before = await readFile(graphFile, 'utf8');
        const entry = JSON.parse(before).entry;
        await openTimeline(view);
        await view.fill('[aria-label="Timeline bookmarks"] input[maxlength="128"]', 'Updated revision');
        await view.click('[aria-label="Timeline bookmarks"] button', {label: 'Add Bookmark'});
        await view.click(timeline + ' button', {label: 'Save Timeline'});
        await waitForTimelineClean(view);
        const newClip = await readFile(file(project, clipPath), 'utf8');
        const fingerprint = createHash('sha256').update(newClip).digest('hex');
        assert.ok(newClip.includes('Updated revision'));
        assert.notEqual(fingerprint, JSON.parse(before).states[0].clip.expected_sha256);

        await view.click(tabs, {label: 'Animator'});
        await view.click('[aria-label="Animator assets"] button', {label: graphPath});
        await view.click(animator + ' [data-state-id=' + quoted(entry) + ']');
        await view.click(animator + ' button', {label: 'Load Authored Clips'});
        await view.click(animator + ' button', {label: 'Use Updated Clip'});
        await view.waitFor(`${element('.animator-save-state')}?.textContent.includes("Unsaved Animator")`, 'the reviewed controller draft');
        assert.equal(await readFile(graphFile, 'utf8'), before, 'rebinding changes only the draft before Save');

        await view.fill(animator + ' .field-row input[maxlength="96"]', 'Ring Again');
        await view.click(animator + ' button', {label: 'Add State'});
        const selected = animator + ' [aria-label="Animator states"] button[aria-pressed="true"]:not([data-state-id=' +
            quoted(entry) + '])';
        const destination = await view.waitFor(`${element(selected)}?.dataset.stateId`, 'the new Animator state selected');
        const to = animator + ' [aria-label="Add transition"] label:nth-child(2) select';
        await view.evaluate(`${element(to)}.focus(); true`);
        await view.key('End', {code: 'End', windowsVirtualKeyCode: 35});
        assert.equal(await view.evaluate(`${element(to)}.value`), destination);
        await view.click(animator + ' button', {label: 'Add Transition'});
        const transition = animator + ' [aria-label="Selected transition"]';
        await view.fill(transition + ' input[max="1000000"]', '240');
        await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
        await view.waitFor(`${element(transition + ' .transition-summary')}?.textContent.includes("After 240 ticks")`,
            'the transition exit delay is committed');
        await view.fill(transition + ' input[max="3600"]', '480');
        await view.key('Tab', {code: 'Tab', windowsVirtualKeyCode: 9});
        await view.waitFor(`${element(transition + ' .transition-summary')}?.textContent.includes("Blend over 480 ticks")`,
            'the transition blend duration is committed');
        await view.key('s', {code: 'KeyS', modifiers: 2, windowsVirtualKeyCode: 83});
        await view.waitFor(`${element('.animator-save-state')}?.textContent.trim() === "Saved"`, 'the saved controller');
        const saved = JSON.parse(await readFile(graphFile, 'utf8'));
        assert.ok(saved.states.every(state => state.clip.expected_sha256 === fingerprint));
        const edge = saved.transitions.find(item => item.from === entry && item.to === destination);
        assert.equal(edge?.blend_ticks, 480);
        assert.equal(edge.exit_after_ticks, 240);

        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'Play mode starts');
        await view.click(runtime + ' button', {label: 'Refresh Runtime'});
        await view.click(runtime + ' [aria-label="Runtime entities"] button', {label: 'Workshop Bell · Authored'});
        const readout = '[aria-label="Animator state"]';
        const progress = '[aria-label="Animator transition blend"]';
        const stateName = element(readout + ' dd:first-of-type') + '?.textContent.trim()';
        await view.waitFor(`(${stateName} === "Ring Once" || ${stateName} === ${quoted(entry)})`, 'the entry state before the transition');
        await view.click(runtime + ' button', {label: 'Follow Runtime'});
        await view.waitFor(`(() => {
            const bar = ${element(progress)};
            return !!bar && bar.max === 480 && bar.value > 0 && bar.value < bar.max &&
                (${stateName} === "Ring Again" || ${stateName} === ${quoted(destination)});
        })()`, 'the active Animator transition and changing blend');
        await view.waitFor(`(() => {
            const state = ${stateName};
            return !${element(progress)} && (state === "Ring Again" || state === ${quoted(destination)});
        })()`, 'the transition settles at its destination');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Stop leaves Play');
        assert.deepEqual(JSON.parse(await readFile(graphFile, 'utf8')), saved);
    }, {openSample: false}));
