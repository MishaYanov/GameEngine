import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const enabled = process.platform === 'win32' && packageDirectory && process.env.GAME_ENGINE_WORLD_CREATION_QUALIFICATION === '1';
const name = 'World Authoring QA';
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const snapshot = invoke + '("editor_snapshot")';
const nativeInput = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const execute = promisify(execFile);

function call(command, args) {
    return invoke + '(' + JSON.stringify(command) + ', ' + JSON.stringify(args) + ')';
}

async function choose(view, selector, test) {
    return await view.evaluate(`(() => {
        const select = document.querySelector(${JSON.stringify(selector)});
        const option = select && [...select.options].find(${test});
        if (!option) return false;
        select.value = option.value;
        select.dispatchEvent(new Event('change', {bubbles: true}));
        return true;
    })()`);
}

async function fillLabeled(view, scope, text, value) {
    const {index} = await view.waitFor(`(() => {
        const labels = [...document.querySelectorAll(${JSON.stringify(scope + ' label')})];
        const index = labels.findIndex(label => label.textContent.trim() === ${JSON.stringify(text)});
        return index >= 0 && {index};
    })()`, 'the ' + text + ' form control');
    // The form’s labeled number and text inputs have no IDs. Use the same label list to scope the active field.
    await view.evaluate(`document.querySelectorAll(${JSON.stringify(scope + ' label')})[${index}]
        .querySelector('input').setAttribute('data-e2e-field', 'active')`);
    try {
        await view.fill(scope + ' input[data-e2e-field="active"]', String(value));
    } finally {
        await view.evaluate(`document.querySelector(${JSON.stringify(scope + ' input[data-e2e-field="active"]')})
            ?.removeAttribute('data-e2e-field')`);
    }
}

async function worldTab(view) {
    if (await view.evaluate('!!document.querySelector("editor-world-map")')) return;
    await view.click('workspace-tabs [role="tab"]', {label: 'World'});
    await view.waitFor('document.querySelector("editor-world-map")', 'World workspace');
}

async function openCell(view, cell) {
    await worldTab(view);
    await view.click('.list-cell[data-cell="' + cell + '"]');
    await view.click('editor-world-map button', {label: 'Open Selected Cell'});
    return await view.waitFor(snapshot + '.then(s => s.active_scene_id === ' +
        JSON.stringify(cell) + ' && s)', 'opened cell ' + cell);
}

async function saveAll(view) {
    const before = await view.invoke('editor_snapshot');
    if (!before.dirty && !before.project_dirty && before.scenes.every(scene => !scene.dirty)) return before;
    await view.click('workspace-toolbar button', {label: 'Save All'});
    const saved = await view.waitFor(snapshot
        + '.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty) && s)',
        'saved project and scenes');
    await view.waitFor('document.querySelector("workspace-toolbar .save-summary")?.textContent.includes("file saved") || ' +
        'document.querySelector("workspace-toolbar .save-summary")?.textContent.includes("files saved")',
        'Save All acknowledgement');
    const issues = await view.evaluate('[...document.querySelectorAll("#workspace-save-results li p")].map(el => el.textContent.trim())');
    assert.deepEqual(issues, [], 'Save All reported a disk error');
    return saved;
}

async function paint(view, cell, reviewWithAgent) {
    await worldTab(view);
    await view.click('.list-cell[data-cell="' + cell + '"]');
    await view.click('editor-foliage-tools summary', {label: 'Foliage'});
    const panel = 'editor-foliage-tools';
    await fillLabeled(view, panel, 'Radius (m)', 1);
    await fillLabeled(view, panel, 'Count', 4);
    await fillLabeled(view, panel, 'Spacing (m)', 0.3);
    const modelSelector = panel + ' label:has(select option[value=""]) select';
    await view.waitFor(`[...document.querySelectorAll(${JSON.stringify(modelSelector + ' option')})]
        .some(option => option.textContent.includes('models/block.glb'))`, 'starter block in the model catalogue');
    assert.ok(await choose(view, modelSelector, '(option) => option.textContent.includes("models/block.glb")'));
    await view.click(panel + ' button', {label: 'Add to Palette'});
    await view.click(panel + ' button', {label: 'Preview Stroke'});
    await view.waitFor('document.querySelector("editor-foliage-tools .review")?.textContent.includes("4 to place")',
        'four deterministic placements on the room floor');
    if (reviewWithAgent) {
        const before = await view.invoke('editor_snapshot');
        await view.click(panel + ' button', {label: 'Review with Agent'});
        const items = '[aria-label="Foliage placements"] > li';
        await view.waitFor(`document.querySelectorAll(${JSON.stringify(items)}).length === 4`,
            'the Agent review contains the four approved placements');
        assert.equal((await view.invoke('editor_snapshot')).revision, before.revision);
        await view.click('editor-agent-change-review button', {label: 'Apply Changes'});
    } else {
        await view.click(panel + ' button', {label: 'Apply Stroke'});
    }
    return await view.waitFor(snapshot + '.then(s => s.document.entities.filter(e => e.foliage_instance).length === 4 && s)',
        'four authored foliage placements');
}

async function addTrail(view, cells) {
    await worldTab(view);
    await view.click('editor-world-map button', {label: 'Edit Trails'});
    await view.waitFor('document.querySelector("editor-world-trail")', 'trail controls');
    const canOpen = await view.evaluate('[...document.querySelectorAll("editor-world-trail button")]' +
        '.some(b => b.textContent.trim() === "Open World")');
    if (canOpen) await view.click('editor-world-trail button', {label: 'Open World'});
    await view.click('editor-world-trail button', {label: 'Place on Map'});
    for (const cell of cells) await view.click('.map-cell[data-cell="' + cell + '"]');
    await view.fill('editor-world-trail [aria-label="Point 1 Z"]', '-2');
    await view.click('editor-world-trail button', {label: 'Preview Trail'});
    await view.waitFor('document.querySelector("editor-world-map .trail-line.reviewed") && ' +
        'document.querySelector("editor-world-trail [role=status]")?.textContent.includes("foliage instances in clearance")',
        'ground-projected trail preview');
    await view.click('editor-world-trail button', {label: 'Save Trail'});
    const trail = await view.waitFor(snapshot +
        '.then(s => s.document.entities.find(e => e.name === "Trail"))', 'authored trail');
    assert.ok(trail.model_path?.endsWith('.glb'), 'The trail must depend on a generated mesh asset');
    return trail;
}

async function searchObject(view, object) {
    await worldTab(view);
    await view.click('editor-world-map button', {label: 'Find Object in Project'});
    await view.fill('#world-object-query', object.key);
    await view.click('editor-world-object-search button[type=submit]');
    await view.waitFor('document.querySelector("editor-world-object-search .result small")?.textContent.includes(' +
        JSON.stringify(object.key) + ')', 'exact project object search result');
    await view.click('editor-world-object-search button.result');
    await view.waitFor(snapshot + '.then(s => s.selection.length === 1 && s.selection[0] === ' +
        JSON.stringify(object.key) + ')', 'cross-cell object selected');
}

async function reviewWorldClearance(view, trail, painted) {
    await view.click('.workspace-primary button.ask-action');
    await view.fill('editor-agent-drawer #agent-question', 'Thin the trees within 5 metres of this trail.');
    const before = await view.invoke('editor_snapshot');
    const scope = await view.invoke('editor_authoring_scope');
    const ids = painted.map(entry => entry.scene);
    await view.click('editor-agent-conversation button', {label: 'Draft Edit'});
    await view.waitFor(`[...document.querySelectorAll('#agent-clear-trail option')]
        .some(option => option.value === ${JSON.stringify(trail.key)})`, 'the exact saved trail');
    assert.ok(await choose(view, '#agent-clear-trail', 'option => option.value === ' + JSON.stringify(trail.key)));
    const checked = await view.evaluate(`[...document.querySelectorAll('editor-agent-change-review fieldset input[type=checkbox]')]
        .filter(input => ${JSON.stringify(ids)}.includes(input.closest('label').textContent.trim()))
        .map(input => { if (!input.checked) input.click(); return input.checked; })`);
    assert.deepEqual(checked, [true, true], 'Choose both exact cells');
    await view.click('editor-agent-change-review button', {label: 'Preview Changes'});
    const removalRows = '[aria-label="Foliage removals by cell"] > li > details > summary';
    const review = await view.waitFor(`[...document.querySelectorAll(${JSON.stringify(removalRows)})]
        .map(summary => summary.textContent.trim()).filter(summary => summary.includes('4 to remove')).length === 2
        && [...document.querySelectorAll(${JSON.stringify(removalRows)})].map(summary => summary.textContent.trim())`,
        'review counts for both cells');
    assert.ok(ids.every(id => review.some(row => row.startsWith(id))));
    assert.equal((await view.invoke('editor_snapshot')).revision, before.revision, 'Preview leaves both scenes untouched');
    const exactCount = painted.map(({object}) => call('editor_search_project_objects', {
        query: object.key, expectedGeneration: scope.workspace_generation,
    }));

    async function waitForHits(count) {
        return await view.waitFor('Promise.all([' + exactCount.join(',') +
            ']).then(results => results.every(result => result.hits.length === ' + count + '))',
            count ? 'both exact foliage entities restored' : 'both exact foliage entities removed');
    }

    await view.click('editor-agent-change-review button', {label: 'Apply Changes'});
    await waitForHits(0);
    await view.click('workspace-toolbar button', {label: 'Undo'});
    await waitForHits(1);
    return review;
}

async function rebuildCanopy(view, cell) {
    await worldTab(view);
    await view.click('.list-cell[data-cell="' + cell + '"]');
    await view.click('editor-world-map button', {label: 'Distant Canopy'});
    await view.click('editor-world-canopy button', {label: 'Rebuild Distant Canopy'});
    await view.waitFor('document.querySelector("editor-world-canopy .status")?.textContent.includes("Up to date")',
        'the generated canopy is current');
    const snapshot = await view.invoke('editor_snapshot');
    const lod = snapshot.project.world_lods.find(entry => entry.canopy?.scene === cell);
    assert.match(lod?.canopy?.source_sha256 ?? '', /^[a-f0-9]{64}$/);
    const proxy = snapshot.document.entities.find(entity => entity.key === lod.proxy);
    assert.match(proxy?.model_path ?? '', /^models\/authored-canopies\/.*\.glb$/);
    return {cell, provenance: lod.canopy, assetPath: proxy.model_path};
}

async function nativeInputFor(viewPid, action, ...args) {
    const result = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativeInput, String(viewPid), join(packageDirectory, 'game-engine-editor.exe'), action, ...args.map(String),
    ], {timeout: 5000, windowsHide: true});
    const focused = JSON.parse(result.stdout);
    assert.equal(focused.pid, viewPid);
    return focused;
}

async function crossBoundary(view, pid, expectedRegion, recordedTicks = null) {
    const state = invoke + '("editor_viewport_editor_state")';
    const route = async () => await view.evaluate(state + '.then(s => s.region_streaming?.route_focus && ' +
        '({focus: s.region_streaming.route_focus, run: s.region_streaming.run_id, resident: s.game_status?.resident_regions}))');
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(state + '.then(s => s.region_streaming?.route_focus?.grounded === true)', 'grounded native Play');
    let pressed = false;
    try {
        const native = await nativeInputFor(pid, 'menu-focus');
        await nativeInputFor(pid, 'click', Math.round(native.width / 2), Math.round(native.height / 2));
        const start = await route();
        assert.ok(start.focus.position[2] > 0);
        await nativeInputFor(pid, 'route-down');
        pressed = true;
        let arrived;
        const deadline = performance.now() + 8000;
        while (performance.now() < deadline) {
            const current = await route();
            assert.equal(current?.run, start.run, 'Keep the persistent Play run across the seam');
            assert.ok(current.focus.grounded, 'Do not lose floor support');
            if (recordedTicks === null ? current.focus.position[2] < -0.65 : current.focus.tick >= start.focus.tick + recordedTicks) {
                arrived = current;
                break;
            }
            await delay(25);
        }
        assert.ok(arrived?.focus.position[2] < 0 && arrived.resident.includes(expectedRegion),
            'The actor must cross into the other loaded cell while grounded');
        return {start, end: arrived, ticks: arrived.focus.tick - start.focus.tick};
    } finally {
        try {
            if (pressed) await nativeInputFor(pid, 'route-up');
        } finally {
            await view.click('workspace-toolbar button', {label: 'Stop'});
            await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Play stopped');
        }
    }
}

async function exportProject(view, root, revision) {
    const destination = join(root, 'exports');
    await mkdir(destination);
    await view.evaluate(`window.worldQualificationExport = {};
        (async () => {
            const build = await ${call('editor_prepare_project_build', {expectedRevision: revision, destination})};
            return await ${invoke}('editor_finish_project_build', {buildId: build.build_id});
        })().then(result => { window.worldQualificationExport.result = result; }, reason => {
            window.worldQualificationExport.error = String(reason);
        }); true`);
    const deadline = performance.now() + 60_000;
    while (performance.now() < deadline) {
        const state = await view.evaluate('window.worldQualificationExport');
        if (state.error) throw new Error(state.error);
        if (state.result) return state.result;
        await delay(50);
    }
    throw new Error('The authored world did not export within 60 seconds');
}

test('a new partitioned project can paint, author trails, review edits, replay, save, reopen and export', {
    skip: !enabled && 'Set GAME_ENGINE_WORLD_CREATION_QUALIFICATION=1 and use the new portable Windows Editor',
    timeout: 230_000,
}, () => withEditor('world-creation-qualification', async ({view, root, pid}) => {
    const report = {
        packageDirectory, buildSha256: createHash('sha256')
            .update(await readFile(join(packageDirectory, 'game-engine-editor.exe'))).digest('hex'), stages: {}
    };

    async function stage(label, run) {
        const start = performance.now();
        try {
            const result = await run();
            report.stages[label] = performance.now() - start;
            return result;
        } catch (error) {
            const failure = {stage: label, error: String(error)};
            (report.failures ??= []).push(failure);
            throw error;
        }
    }

    const folder = join(root, name);
    const manifest = join(folder, 'project.json');
    try {
        await view.resize(1440, 900);
        const opened = await stage('newProject', async () => {
            assert.ok(await choose(view, '#project-template', '(option) => option.value === "first_playable"'));
            await view.fill('#project-name', name);
            await view.fill('#destination', root);
            await view.click('app-project-setup button[type=submit]');
            return await view.waitFor(snapshot + '.then(s => s.project.name === ' + JSON.stringify(name) + ' && s)',
                'a freshly created First Playable project');
        });
        const grid = await stage('grid', async () => {
            await worldTab(view);
            await view.click('editor-world-map button', {label: 'Create First Grid'});
            for (const [label, value] of Object.entries({
                'Origin X (m)': -4, 'Origin Z (m)': -8, 'Cell size (m)': 8,
                'Columns': 1, 'Rows': 2, 'Preload distance (m)': 1, 'Release distance (m)': 2,
            })) await fillLabeled(view, 'editor-world-grid', label, value);
            await view.click('editor-world-grid button', {label: 'Preview Grid'});
            const list = 'editor-world-grid [aria-label="Proposed scene files"] li';
            await view.waitFor(`document.querySelectorAll(${JSON.stringify(list)}).length === 2`, 'two planned scene documents');
            await view.click('editor-world-grid button', {label: 'Create Cells'});
            const created = await view.waitFor(snapshot + '.then(s => s.project.world_regions?.length === 2 && s)',
                'the two authored world cells');
            await view.waitFor('document.querySelectorAll("editor-world-map .list-cell").length === 2', 'both cells on the map');
            return created.project.world_regions.sort((left, right) => left.bounds.min[2] - right.bounds.min[2]);
        });
        report.grid = grid;
        const north = grid[0].scene;
        const south = grid[1].scene;
        const painted = await stage('paint', async () => {
            const entries = [];
            for (const scene of [north, south]) {
                await openCell(view, scene);
                const changed = await paint(view, scene, scene === north);
                await saveAll(view);
                entries.push({scene, object: changed.document.entities.find(entity => entity.foliage_instance)});
            }
            return entries;
        });
        const trail = await stage('drawTrail', async () => {
            const authored = await addTrail(view, [north, south]);
            await saveAll(view);
            return authored;
        });
        await stage('search', () => searchObject(view, painted[0].object));
        report.agentReview = await stage('reviewUndo', () => reviewWorldClearance(view, trail, painted));
        const saved = await stage('save', () => saveAll(view));
        await stage('reopen', async () => {
            const result = await view.evaluate(call('editor_open_project', {
                manifestPath: manifest, expectedRevision: saved.revision, discardUnsaved: false,
            }) + '.catch(message => { throw new Error(String(message)); })');
            assert.equal(result.active_scene_id, opened.active_scene_id);
            assert.deepEqual(result.project.world_regions, grid);
            assert.ok(result.document.entities.some(entity => entity.key === trail.key && entity.model_path === trail.model_path));
            await view.evaluate('location.replace("/editor"); true');
            await view.waitFor('document.querySelector("editor-workspace")', 'reopened authoring workspace');
        });
        report.canopy = await stage('rebuildCanopy', async () => {
            const canopy = await rebuildCanopy(view, north);
            await saveAll(view);
            return canopy;
        });
        let replayFailure;
        try {
            await stage('replay', async () => {
                const recorded = await crossBoundary(view, pid, north);
                const replayed = await crossBoundary(view, pid, north, recorded.ticks);
                report.replay = {recorded, replayed};
                assert.ok(Math.abs(replayed.end.focus.position[2] - recorded.end.focus.position[2]) < 0.75);
            });
        } catch (error) {
            // Export remains independently verifiable if the desktop refused keyboard focus.
            replayFailure = error;
        }

        await stage('export', async () => {
            const before = await view.invoke('editor_snapshot');
            const result = await exportProject(view, root, before.revision);
            const saved = JSON.parse(await readFile(manifest, 'utf8'));
            const exported = JSON.parse(await readFile(join(result.path, 'project.json'), 'utf8'));
            assert.deepEqual(exported.world_regions, saved.world_regions);
            for (const cell of grid) {
                const source = saved.scenes.find(scene => scene.id === cell.scene);
                const output = exported.scenes.find(scene => scene.id === cell.scene);
                assert.equal(output?.asset_path, source.asset_path, 'Export ' + cell.scene);
                const emitted = JSON.parse(await readFile(join(result.path, 'assets', output.asset_path), 'utf8'));
                const {object} = painted.find(entry => entry.scene === cell.scene);
                assert.ok(emitted.entities.some(entity => entity.key === object.key && entity.name === object.name));
            }
            assert.ok((await readFile(join(result.path, 'assets', trail.model_path))).byteLength > 0,
                'Include the derived trail mesh');
            assert.ok(exported.world_lods.some(lod => lod.canopy?.scene === report.canopy.cell &&
                lod.canopy?.source_sha256 === report.canopy.provenance.source_sha256));
            assert.ok((await readFile(join(result.path, 'assets', report.canopy.assetPath))).byteLength > 0,
                'Include the generated canopy proxy');
            const env = {
                ...process.env, APPDATA: join(root, 'appdata'), LOCALAPPDATA: join(root, 'local'),
                TMP: join(root, 'temp'), TEMP: join(root, 'temp'), ENGINE_LOG_DIR: join(root, 'logs'),
            };
            const standalone = await execute(join(result.path, 'game.exe'), ['--smoke-test'], {
                cwd: result.path, timeout: 30_000, env, windowsHide: true,
            });
            assert.match(standalone.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
            report.export = result.path;
        });
        if (replayFailure) throw replayFailure;
    } finally {
        const evidence = join(root, 'world-creation-qualification.json');
        await writeFile(evidence, JSON.stringify(report, null, 2) + '\n');
        console.log('New world qualification evidence at ' + evidence);
    }
}, {openSample: false}));
