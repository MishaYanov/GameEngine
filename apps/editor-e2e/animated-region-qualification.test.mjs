import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, readFile, readdir, rename, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';

import {packageDirectory, withEditor} from './desktop.mjs';
import {animationAsset, animationKey, name, northId, optionalId, residency, southId, worldId, writeAnimatedRegionFixture} from './animated-region-fixture.mjs';
import {choosePlaytestFile, installedPlaytest} from './playtest-native-support.mjs';
import {expectedStreamedOcclusions, expectedStreamedTriangleSavings, writeStreamedVisibilityFixture} from './streamed-visibility-fixture.mjs';

const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const rendered = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const playtestTools = 'editor-playtest-tools';
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const exec = promisify(execFile);

test('Editor and independent Player resume the native region pose and keep a grounded route within residency limits', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the packaged Windows Editor and an isolated output directory' : false,
    timeout: 180_000,
}, async () => {
    const report = {editor: {}, player: {}};
    let installed;
    await withEditor('animated-region', async ({view, root, pid}) => {
        const source = join(root, 'animated-source');
        const manifest = await writeAnimatedRegionFixture(source);
        const editorImage = join(packageDirectory, 'game-engine-editor.exe');
        const editorLogs = join(root, 'logs');
        try {
            await openWorkspace(view, manifest, null);
            await view.resize(1440, 900);
            const low = {...residency, max_live_gpu_bytes: 1};
            await authorBudget(view, low);
            await view.click('workspace-toolbar button', {label: 'Play'});
            report.editor.overBaseline = await waitFor(async () => {
                const sample = await editorSample(view);
                return sample?.focus.grounded && sample.baseline?.kind === 'gpu_bytes' && sample;
            }, 'over-budget persistent world remains playable');
            assert.equal(report.editor.overBaseline.resident_regions.length, 0);
            assert.equal(report.editor.overBaseline.baseline.limit, 1);
            const baselineGpu = report.editor.overBaseline.usage.live_gpu_bytes;
            assert.ok(baselineGpu > 1);
            await stopEditor(view);

            await authorBudget(view, {...residency, max_live_gpu_bytes: baselineGpu});
            await view.click('workspace-toolbar button', {label: 'Play'});
            report.editor.rejectedCell = await waitFor(async () => {
                const sample = await editorSample(view);
                return sample?.focus.grounded && sample.budget?.scene_id === southId
                    && sample.budget.budget.kind === 'gpu_bytes' && !sample.baseline && sample;
            }, 'native GPU budget denies the animated cell without retiring the persistent world');
            assert.equal(report.editor.rejectedCell.resident_regions.length, 0);
            assert.equal(report.editor.rejectedCell.usage.live_gpu_bytes, baselineGpu);
            assert.ok(report.editor.rejectedCell.budget.budget.required > baselineGpu);
            await stopEditor(view);

            await authorBudget(view, residency);
            const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved residency settings');
            assert.deepEqual(saved.project.world_residency, [residency]);
            assert.deepEqual((await readJson(manifest)).world_residency, [residency]);
            await openWorkspace(view, manifest, saved.revision);
            assert.deepEqual((await view.invoke('editor_snapshot')).project.world_residency, [residency]);

            const north = join(source, 'assets', 'scenes', `${northId}.json`);
            const missing = `${north}.missing`;
            report.editor.initial = await editorPlay(view, pid, editorImage);
            const editor = {pid, image: editorImage, observe: () => editorSample(view)};
            await rename(north, missing);
            let restored = false;
            try {
                await nativeInput(pid, editorImage, 'route-down');
                const blocked = await waitFor(async () => {
                    const state = await editorSample(view);
                    return state?.events.some(event => event.scene_id === northId && event.phase === 'failed') && state;
                }, 'northbound route observes the missing region');
                assert.ok(blocked.focus.position[2] >= 0, 'The unavailable north cell keeps the actor on its ready side');
                report.editor.missing = blocked;
                await rename(missing, north);
                restored = true;
                await view.invoke('editor_viewport_action', {action: {type: 'retry_world_region', run_id: blocked.run_id, scene_id: northId}});
                report.editor.retried = await waitFor(async () => {
                    const state = await editorSample(view);
                    return state?.run_id === blocked.run_id && state.resident_regions.includes(northId) && state;
                }, 'the restored cell attaches in the existing run');
                // The retry is driven through the workspace. Reacquire native focus
                // before testing traversal so editor focus cannot swallow the route.
                await nativeInput(pid, editorImage, 'route-up');
                await focusEditorRoute(view, pid, editorImage);
                await nativeInput(pid, editorImage, 'route-hold', 1200, 0);
                report.editor.outbound = await waitFor(async () => {
                    const state = await editorSample(view);
                    if (!state) return null;
                    report.editor.lastOutbound = state;
                    assert.equal(state.run_id, blocked.run_id);
                    assert.equal(state.focus.grounded, true);
                    if (!arrivedNorth(state)) await nativeInput(pid, editorImage, 'route-hold', 550, 0);
                    return arrivedNorth(state) && state;
                }, 'the restored cell admits the grounded route without a new run');
            } finally {
                if (!restored) await rename(missing, north);
                await nativeInput(pid, editorImage, 'route-up');
            }
            report.editor.returned = await drive(editor, true, sample => arrivedSouth(sample));
            assert.equal(report.editor.returned.run_id, report.editor.initial.run_id);
            assert.ok(report.editor.outbound.events.some(event => event.scene_id === optionalId && event.phase === 'unloaded'),
                'Pressure safely reclaimed the optional garden before loading north');
            assert.ok(report.editor.outbound.usage.retained_cpu_bytes > 0);
            assert.ok(report.editor.returned.usage.live_gpu_bytes <= residency.max_live_gpu_bytes);
            report.editor.phases = await waitFor(async () => verifyPhases(await readLogs(editorLogs)), 'Editor published three animated boundaries');
            report.editor.residency = await waitFor(async () => residencyEvidence(await readLogs(editorLogs)), 'Editor committed bounded native resources');
            await stopEditor(view);

            const restarted = await editorPlay(view, pid, editorImage);
            assert.notEqual(restarted.run_id, report.editor.initial.run_id);
            const fresh = await waitFor(async () => (await regionEvents(editorLogs)).filter(event => event.attaching).at(2), 'fresh run stages a reset phase');
            assert.equal(fresh.elapsed_ticks, 0);
            assert.equal(fresh.pose_sha256, report.editor.phases[0].pose_sha256);
            await stopEditor(view);

            const destination = join(root, 'exports');
            await mkdir(destination);
            const after = await view.invoke('editor_snapshot');
            const build = await view.invoke('editor_prepare_project_build', {expectedRevision: after.revision, destination});
            const product = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
            assert.deepEqual((await readJson(join(product.path, 'project.json'))).world_residency, [residency]);
            assert.deepEqual(await readFile(join(product.path, 'assets', animationAsset)), await readFile(join(source, 'assets', animationAsset)));
            await rename(source, join(root, 'source-unavailable'));
            installed = {root, path: product.path};
        } finally {
            await writeFile(join(root, 'animated-region-report.json'), JSON.stringify(report, null, 2));
            console.log(`Animated region qualification evidence: ${root}`);
        }
    }, {openSample: false, environment: {ENGINE_LOG_MODE: 'debug'}});

    // The authoring window has closed. The exported Player now owns the route
    // and uses separate profile directories with the source unavailable.
    try {
        report.player = await runPlayer(installed.root, installed.path);
        assert.equal(report.player.phases[0].pose_sha256, report.editor.phases[0].pose_sha256, 'Hosts agree on the initial native palette');
    } finally {
        await writeFile(join(installed.root, 'animated-region-report.json'), JSON.stringify(report, null, 2));
    }
});

test('Streamed Gate B replays one grounded route with resumed animation and compares native visibility', {
    skip: process.platform !== 'win32' || !packageDirectory || !process.env.GAME_ENGINE_EDITOR_E2E_ROOT
        ? 'Set the packaged Windows Editor and an isolated output directory' : false,
    timeout: 650_000,
}, async () => {
    const report = {editor: {}};
    let installed;
    await withEditor('streamed-world-gate', async ({view, root, pid}) => {
        const source = join(root, 'streamed-source');
        const fixture = await writeStreamedVisibilityFixture(source);
        const image = join(packageDirectory, 'game-engine-editor.exe');
        const trace = join(root, 'streamed-route.json');
        await openWorkspace(view, fixture.manifest, null);
        await view.resize(1440, 900);
        await authorBudget(view, residency);
        const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved combined fixture');
        assert.deepEqual(saved.project.visibility, fixture.visibility);
        await openWorkspace(view, fixture.manifest, saved.revision);

        await openPlaytestTools(view);
        await view.click(`${playtestTools} button`, {label: 'Record Next Play'});
        await view.waitFor(`document.querySelector('${playtestTools}')?.innerText.includes('Recording is armed.')`, 'armed streamed recording');
        report.editor.initial = await editorPlay(view, pid, image);
        const retry = {action: {type: 'retry_world_region', run_id: report.editor.initial.run_id, scene_id: northId}};
        const retryError = await view.evaluate(`window.__TAURI_INTERNALS__.invoke('editor_viewport_action',
            ${JSON.stringify(retry)}).then(() => '', error => String(error))`);
        assert.match(retryError, /Finish or cancel the playtest before retrying a world cell/);
        const owner = {pid, image, observe: () => editorSample(view)};
        report.editor.outbound = await drive(owner, false, arrivedNorth);
        report.editor.visibility = await view.waitFor(rendered + `.then(s => s.render_visibility?.occluded_entities === ${expectedStreamedOcclusions} && s.render_visibility.lod_entities === 1 && s.render_visibility)`,
            'streamed north court publishes its visible mesh variant and occlusion');
        await waitFor(async () => {
            const current = await editorSample(view);
            return current?.focus.grounded && current.focus.tick >= report.editor.outbound.focus.tick + 330 && current;
        }, 'five seconds of grounded north court evidence');
        report.editor.returned = await drive(owner, true, sample => arrivedSouth(sample)
            && sample.focus.position[2] > 3.35 && !sample.resident_regions.includes(northId));
        report.editor.phases = await waitFor(async () => verifyPhases(await readLogs(join(root, 'logs'))), 'Editor streamed animation phases');
        await stopEditor(view);
        await openPlaytestTools(view);
        await view.click(`${playtestTools} button`, {label: 'Export Playtest'});
        await choosePlaytestFile(pid, root, 'Export Playtest', trace);
        const status = 'window.__TAURI_INTERNALS__.invoke("editor_playtest_status", {expectedGeneration:' + (await view.invoke('editor_authoring_scope')).workspace_generation + '})';
        report.recording = await view.waitFor(status + '.then(s => s.recording === "idle" && s.result)', 'exported streamed recording');
        await view.click(`${playtestTools} button`, {label: 'Replay Playtest'});
        await choosePlaytestFile(pid, root, 'Replay Playtest', trace);
        await view.waitFor(status + '.then(s => s.replaying)', 'streamed replay started');
        const terminal = await waitFor(() => view.evaluate(status + '.then(s => !s.replaying && (s.result || s.error) && s)'),
            'streamed replay completed', 190_000);
        assert.equal(terminal.error, undefined, terminal.error);
        report.editor.replay = terminal.result;
        assert.deepEqual(report.editor.replay, report.recording);

        const destination = join(root, 'exports');
        await mkdir(destination);
        const current = await view.invoke('editor_snapshot');
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: current.revision, destination});
        const product = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.deepEqual((await readJson(join(product.path, 'project.json'))).visibility, fixture.visibility);
        await rename(source, join(root, 'source-unavailable'));
        installed = {root, path: product.path, trace};
    }, {openSample: false, environment: {ENGINE_LOG_MODE: 'debug', ENGINE_OCCLUSION: '1', ENGINE_MESH_LODS: '1'}});

    for (const [key, toggle] of [['reference', '0'], ['optimized', '1']]) {
        const arm = await installedPlaytest(installed.path, installed.trace, join(installed.root, key),
            {environment: {ENGINE_OCCLUSION: toggle, ENGINE_MESH_LODS: toggle}, timeout: 190_000});
        assert.deepEqual(arm.summary, report.recording);
        const records = await readLogs(arm.logs);
        const visibility = records.filter(row => row.component === 'game_visibility' && row.message.startsWith('full_detail='))
            .map(row => Object.fromEntries([...row.message.matchAll(/(\w+)=(\d+)/g)].map(match => [match[1], Number(match[2])])));
        report[key] = {visibility, phases: verifyPhases(records), residency: residencyEvidence(records)};
        assert.ok(report[key].phases && report[key].residency, 'Replay visits north and restores the same animation phase');
    }
    assert.ok(report.reference.visibility.length > 1);
    assert.ok(report.reference.visibility.every(value => value.occluded === 0 && value.lod === 0));
    const optimizedNorth = report.optimized.visibility.find(value => value.occluded === expectedStreamedOcclusions && value.lod === 1);
    assert.ok(optimizedNorth, 'The north courtyard culls the hidden group and substitutes the visible LOD');
    assert.ok(report.reference.visibility.some(value => value.triangles === optimizedNorth.triangles + expectedStreamedTriangleSavings),
        'The matched full-detail north courtyard reports the expected triangle difference');
    await writeFile(join(installed.root, 'streamed-world-gate-report.json'), JSON.stringify(report, null, 2));
});

async function openPlaytestTools(view) {
    if (!await view.evaluate(`document.querySelector('${playtestTools} > details')?.open`)) {
        await view.click(`${playtestTools} > details > summary`);
    }
}

async function openWorkspace(view, manifest, expectedRevision) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(name)})`, 'animated courtyard workspace');
}

async function authorBudget(view, target) {
    const panel = 'editor-world-residency-budget';
    if (!await view.evaluate(`!!document.querySelector('${panel}')`)) {
        await view.click('workspace-tabs [role="tab"]', {label: 'World'});
    }
    if (!await view.evaluate(`!!document.querySelector('${panel} details[open]')`)) {
        await view.click(`${panel} summary`, {label: 'Residency budgets'});
    }
    for (const [index, value] of [target.max_resident_cells, target.max_retained_cpu_bytes, target.max_live_gpu_bytes].entries()) {
        await view.fill(`${panel} label:nth-of-type(${index + 1}) input`, String(value));
    }
    await view.click(`${panel} button`, {label: 'Apply Residency Budgets'});
    await view.waitFor(snapshot + `.then(s => s.project_dirty && s.project.world_residency?.[0]?.max_live_gpu_bytes === ${target.max_live_gpu_bytes})`, 'applied world residency');
    await view.click('workspace-toolbar button', {label: 'Save All'});
    await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty)', 'saved residency budgets');
}

async function editorPlay(view, pid, image) {
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(viewport + `.then(s => s.region_streaming?.route_focus?.grounded && s.game_status.resident_regions.includes(${JSON.stringify(optionalId)}))`,
        'both the south room and optional garden are ready');
    await focusEditorRoute(view, pid, image);
    const initial = await editorSample(view);
    assert.ok(initial.resident_regions.includes(southId) && initial.resident_regions.includes(optionalId));
    return initial;
}

async function focusEditorRoute(view, pid, image) {
    await view.send('Page.bringToFront').catch(() => undefined);
    const native = await nativeInput(pid, image, 'menu-focus');
    await nativeInput(pid, image, 'click', Math.round(native.width / 2), Math.round(native.height / 2));
}

async function stopEditor(view) {
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'isolated Play stopped');
}

async function editorSample(view) {
    const status = await view.invoke('editor_viewport_editor_state');
    const stream = status.region_streaming;
    const game = status.game_status;
    if (!stream?.route_focus || !game || stream.run_id !== game.run_id) return null;
    return {...game, resident_regions: game.resident_regions ?? [],
        focus: stream.route_focus, events: stream.events, usage: stream.residency_usage,
        budget: stream.budget_block, baseline: stream.baseline_budget};
}

async function drive(owner, reverse, reached) {
    const initial = await waitFor(owner.observe, 'starting sample');
    let last = initial;
    const direction = reverse ? [1] : [];
    if (owner.player) await nativeInput(owner.pid, owner.image, 'player-route-down', ...direction);
    try {
        return await waitFor(async () => {
            const current = await owner.observe();
            if (!current) return null;
            last = current;
            assert.equal(current.run_id, initial.run_id);
            assert.equal(current.scene_generation, initial.scene_generation);
            assert.equal(current.scene_id, worldId);
            assert.equal(current.focus.grounded, true, 'The actor must retain floor support');
            assert.ok(current.resident_regions.length <= residency.max_resident_cells);
            if (reached(current)) return current;
            if (!owner.player) await nativeInput(owner.pid, owner.image, 'route-hold', 850, Number(reverse));
            return null;
        }, reverse ? 'grounded return to the south' : 'grounded northbound route');
    } catch (error) {
        throw new Error(`${error.message}. Last native sample ${JSON.stringify(last)}`, {cause: error});
    } finally {
        if (owner.player) await nativeInput(owner.pid, owner.image, 'player-route-up', ...direction);
    }
}

function arrivedNorth(sample) {
    return sample.focus.position[2] < -3.35 && sample.resident_regions.includes(northId)
        && !sample.resident_regions.includes(optionalId) && !sample.resident_regions.includes(southId);
}

function arrivedSouth(sample) {
    return sample.focus.position[2] > 1.35 && sample.resident_regions.includes(southId);
}

async function runPlayer(root, installation) {
    const image = join(installation, 'game.exe');
    const scratch = join(root, 'standalone');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TMP', 'TEMP', 'ENGINE_LOG_DIR'].map(key => [key, join(scratch, key.toLowerCase())]));
    await Promise.all(Object.values(paths).map(path => mkdir(path, {recursive: true})));
    assert.deepEqual(await readFile(image), await readFile(join(packageDirectory, 'release', 'player', 'game.exe')));
    const trace = join(scratch, 'route-record.json');
    const player = spawn(image, ['--record-playtrace', trace], {cwd: scratch, stdio: ['ignore', 'ignore', 'pipe'], windowsHide: true,
        env: {...process.env, ...paths, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1'}});
    const exited = new Promise(resolve => {
        player.once('error', error => resolve({error}));
        player.once('close', code => resolve({code}));
    });
    const lines = createInterface({input: player.stderr});
    const samples = [];
    lines.on('line', line => {
        const match = /^\[Debug\] \[world_route_replay\] (\{.*\}) \(.*\)$/.exec(line);
        if (match) samples.push(JSON.parse(match[1]));
    });
    const observe = () => {
        assert.equal(player.exitCode, null, 'Player exited before the route finished');
        return samples.at(-1);
    };
    try {
        await waitFor(async () => {
            try { return await nativeInput(player.pid, image, 'player-route-focus'); }
            catch (error) {
                if (!/foreground|Expected one native viewport/.test(String(error.message))) throw error;
                return null;
            }
        }, 'independent Player foreground');
        const initial = await waitFor(() => {
            const sample = observe();
            return sample?.focus.grounded && sample.resident_regions.includes(optionalId) && sample;
        }, 'independent Player loaded its south room and optional garden');
        const owner = {pid: player.pid, image, player: true, observe};
        const outbound = await drive(owner, false, arrivedNorth);
        const returned = await drive(owner, true, arrivedSouth);
        await nativeInput(player.pid, image, 'player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(8000, {timeout: true}, {ref: false})]), {code: 0});
        const phases = await waitFor(async () => verifyPhases(await readLogs(paths.ENGINE_LOG_DIR)), 'Player published three animated boundaries');
        const allocations = await waitFor(async () => residencyEvidence(await readLogs(paths.ENGINE_LOG_DIR)), 'Player committed bounded native resources');
        const recording = await readJson(trace);
        assert.ok(recording.actions.some(action => action.type === 'tick' && action.count > 0));
        return {initial, outbound, returned, phases, residency: allocations, recordedActions: recording.actions.length};
    } finally {
        lines.close();
        if (player.exitCode === null && player.pid !== undefined) player.kill();
        await Promise.race([exited, delay(1200, undefined, {ref: false})]);
        await writeFile(join(scratch, 'route-samples.json'), JSON.stringify(samples, null, 2));
    }
}

async function readLogs(root) {
    const sessions = (await readdir(root, {withFileTypes: true})).filter(entry => entry.isDirectory());
    const output = [];
    for (const session of sessions) {
        const directory = join(root, session.name);
        for (const file of (await readdir(directory)).filter(name => /^\d+\.jsonl$/.test(name)).sort()) {
            const raw = await readFile(join(directory, file), 'utf8');
            // The logger may still be appending the final record.
            output.push(...raw.split(/\r?\n/).slice(0, -1).filter(Boolean).map(JSON.parse));
        }
    }
    return output;
}

async function regionEvents(root) {
    return extractPhases(await readLogs(root));
}

function extractPhases(records) {
    return records.filter(record => record.component === 'world_region_animation').map(record => JSON.parse(record.message))
        .filter(record => record.scene_id === southId && record.entity_key === animationKey);
}

function verifyPhases(records) {
    const phases = extractPhases(records).slice(0, 3);
    if (phases.length !== 3) return null;
    const [start, retired, resumed] = phases;
    assert.deepEqual(phases.map(phase => phase.attaching), [true, false, true]);
    assert.equal(start.elapsed_ticks, 0);
    assert.ok(retired.elapsed_ticks > 0);
    assert.notEqual(start.pose_sha256, retired.pose_sha256, 'Retirement occurred at a visibly distinct clip phase');
    assert.equal(resumed.elapsed_ticks, retired.elapsed_ticks, 'The clip does not advance while its cell is absent');
    assert.equal(resumed.pose_sha256, retired.pose_sha256);
    assert.equal(resumed.native_pose_sha256, retired.pose_sha256, 'The first native palette uses the resumed pose');
    return phases;
}

function residencyEvidence(records) {
    const commits = records.filter(record => record.component === 'world_streaming').flatMap(record => {
        const matched = /^Region change committed: region=([^,]+), attach=(true|false), elapsed_us=(\d+),(?: prefetch_us=(\d+),)? cells=(\d+), cpu_bytes=(\d+), gpu_bytes=(\d+)$/.exec(record.message);
        if (!matched) return [];
        const [, region, attach, elapsed, prefetch, cells, cpu, gpu] = matched;
        return [{region, attach: attach === 'true', staging_us: Number(elapsed), prefetch_us: prefetch ? Number(prefetch) : null,
            resident_cells: Number(cells), retained_cpu_bytes: Number(cpu), live_gpu_bytes: Number(gpu)}];
    });
    const south = commits.filter(commit => commit.region === southId && commit.attach);
    if (south.length < 2) return null;
    for (const commit of commits) {
        assert.ok(commit.resident_cells <= residency.max_resident_cells);
        assert.ok(commit.retained_cpu_bytes <= residency.max_retained_cpu_bytes);
        assert.ok(commit.live_gpu_bytes <= residency.max_live_gpu_bytes);
    }
    assert.ok(commits.some(commit => commit.region === optionalId && !commit.attach));
    const [initial, restored] = south;
    const matchingTopology = commits.slice(commits.indexOf(restored) + 1)
        .find(commit => commit.region === northId && !commit.attach) ?? restored;
    assert.equal(matchingTopology.live_gpu_bytes, initial.live_gpu_bytes, 'Revisit reestablishes the same logical asset residency');
    return commits;
}

async function nativeInput(pid, image, action, ...arguments_) {
    const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), image, action, ...arguments_.map(String),
    ], {timeout: 6000, windowsHide: true});
    const result = JSON.parse(stdout);
    assert.equal(result.pid, pid);
    return result;
}

async function readJson(path) { return JSON.parse(await readFile(path, 'utf8')); }

async function waitFor(read, description, timeout = 24_000) {
    const deadline = performance.now() + timeout;
    while (performance.now() < deadline) {
        const result = await read();
        if (result) return result;
        await delay(45);
    }
    throw new Error(`Did not reach ${description}`);
}
