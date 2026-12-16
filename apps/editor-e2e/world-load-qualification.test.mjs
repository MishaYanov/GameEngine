import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import {cp, readdir, readFile, writeFile} from 'node:fs/promises';
import {cpus, release, totalmem, version} from 'node:os';
import {createInterface} from 'node:readline';
import {dirname, isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {summarizeByBuildAndCacheState} from './world-load-qualification.mjs';

const fixture = process.env.GAME_ENGINE_WORLD_FIXTURE;
const count = Number(process.env.GAME_ENGINE_WORLD_QUALIFICATION_RUNS ?? 0);
const phase = process.env.GAME_ENGINE_WORLD_QUALIFICATION_PHASE ?? 'all';
if (phase !== 'all' && phase !== 'loads') throw new Error('Set GAME_ENGINE_WORLD_QUALIFICATION_PHASE to all or loads');
if (!Number.isSafeInteger(count) || count < 0 || count > 10) {
    throw new Error('Set GAME_ENGINE_WORLD_QUALIFICATION_RUNS to a number between 1 and 10');
}
const execute = promisify(execFile);
const nativeInput = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const viewportStatus = invoke + '("editor_viewport_status")';
const initialCell = 'cell-f03';
const nextCell = 'cell-e03';
const width = 1440;
const height = 900;

test('summaries keep builds, fixture versions, scenarios and first/repeated visits separate', () => {
    const run = {buildSha256: 'build1', fixtureSha256: 'fixture1', scenario: 'open-cell', cacheState: 'first-visit'};
    const summary = summarizeByBuildAndCacheState([
        {...run, openToPresentMs: 100, nativeWorkingSetBytes: 1500},
        {...run, openToPresentMs: 300},
        {...run, openToPresentMs: 900, failure: 'render timeout'},
        {...run, cacheState: 'repeated-visit', openToPresentMs: 50},
        {...run, fixtureSha256: 'fixture2', openToPresentMs: 70},
        {...run, buildSha256: 'build2', openToPresentMs: 30},
        {...run, scenario: 'open-project', openToPresentMs: 1700},
    ]);
    assert.equal(summary.length, 5);
    assert.equal(summary[0].failed, 1);
    assert.deepEqual(summary[0].measurements.openToPresentMs, {samples: 2, min: 100, max: 300, p50: 200, p95: 290});
    assert.equal(summary[0].measurements.nativeWorkingSetBytes.samples, 1);
    assert.equal(summary[0].measurements.seamGpuFrameMs, undefined);
});

function hash(buffer) {
    return createHash('sha256').update(buffer).digest('hex');
}

async function payloadHashes(root, directory = root) {
    const entries = await readdir(directory, {withFileTypes: true});
    const hashes = [];
    for (const entry of entries) {
        const absolute = join(directory, entry.name);
        if (entry.isDirectory()) hashes.push(...await payloadHashes(root, absolute));
        else if (entry.isFile()) {
            const digest = createHash('sha256');
            for await (const chunk of createReadStream(absolute)) digest.update(chunk);
            hashes.push([relative(root, absolute).split('\\').join('/'), digest.digest('hex')]);
        }
    }
    return hashes.sort(([left], [right]) => left.localeCompare(right, 'en'));
}

async function sceneLoadRecords(directory) {
    const files = await readdir(directory, {recursive: true, withFileTypes: true});
    const timing = new Map();
    for (const file of files) {
        if (!file.isFile() || !file.name.endsWith('.jsonl')) continue;
        const lines = createInterface({input: createReadStream(join(file.parentPath, file.name)), crlfDelay: Infinity});
        for await (const line of lines) {
            if (!line.trim()) continue;
            const record = JSON.parse(line);
            if (record.component !== 'scene_load') continue;
            const entry = JSON.parse(record.message);
            if (entry.outcome === 'presented') timing.set(entry.request_id, entry);
        }
    }
    return timing;
}

async function attachNativePhases(runs, directory) {
    const records = await sceneLoadRecords(join(directory, 'logs'));
    for (const run of runs) {
        const entry = records.get(run.nativeRequestId);
        if (!entry) continue;
        const spans = {
            nativeCpuMs: entry.cpu_us, nativeQueueMs: entry.queue_us,
            nativeGpuPreparationMs: entry.gpu_us, nativePresentationMs: entry.presentation_us,
        };
        for (const [metric, micros] of Object.entries(spans)) {
            if (Number.isFinite(micros)) run[metric] = micros / 1000;
        }
    }
}

async function memory(view, pid) {
    const heap = await view.send('Runtime.getHeapUsage');
    const {stdout} = await execute('powershell.exe', [
        '-NoProfile', '-NonInteractive', '-Command', '(Get-Process -Id ' + Number(pid) + ').WorkingSet64',
    ], {timeout: 5000, windowsHide: true});
    const nativeWorkingSetBytes = Number(stdout.trim());
    assert.ok(Number.isSafeInteger(nativeWorkingSetBytes) && nativeWorkingSetBytes > 0);
    return {nativeWorkingSetBytes, webViewJsHeapUsedBytes: heap.usedSize};
}

async function nativeKey(pid, action, ...args) {
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativeInput, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action, ...args.map(String),
    ], {timeout: 5000, windowsHide: true});
    const result = JSON.parse(stdout);
    assert.equal(result.pid, pid);
    return result;
}

async function beginFrameGaps(view) {
    await view.evaluate(`(() => {
        const sample = {active: true, maximum: 0, count: 0};
        let previous = performance.now();
        function tick(time) {
            if (!sample.active) return;
            sample.maximum = Math.max(sample.maximum, time - previous);
            sample.count++;
            previous = time;
            requestAnimationFrame(tick);
        }
        window.worldQualificationFrames = sample;
        requestAnimationFrame(tick);
        return true;
    })()`);
}

async function finishFrameGaps(view) {
    return await view.evaluate(`(() => {
        const sample = window.worldQualificationFrames;
        sample.active = false;
        return sample.count > 0 ? sample.maximum : null;
    })()`);
}

async function waitForScene(view, exact) {
    const start = performance.now();
    let seenError;
    while (performance.now() - start < 32_000) {
        const status = await view.evaluate(viewportStatus);
        seenError = status.error;
        if (status.error && status.scene_load?.scene_id === exact.active_scene_id) throw new Error(status.error);
        if (status.visible && status.draw_calls > 0 && status.scene_load?.stage === 'presented' &&
            status.scene_load.scene_id === exact.active_scene_id && status.scene_load.scene_revision === exact.scene_revision) {
            return status;
        }
        await delay(24);
    }
    throw new Error('Scene never reached native Present: ' + exact.active_scene_id + ' (' + (seenError ?? 'no error') + ')');
}

async function switchScene(view, id, path) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    const picker = 'dialog[open] editor-search-picker.scene-picker';
    const search = picker + ' input[role="combobox"]';
    await view.fill(search, path);
    const option = picker + ' [aria-label="Scene results"] [role="option"][aria-selected="true"] > span';
    await view.waitFor('document.querySelector(' + JSON.stringify(option) + ')?.textContent === ' +
        JSON.stringify(path), 'the exact registered scene');
    const started = performance.now();
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    const snapshot = await view.waitFor(invoke + '("editor_snapshot").then(s => s.active_scene_id === ' +
        JSON.stringify(id) + ' && s)', 'the scene switch acknowledgement');
    if (await view.evaluate('!!document.querySelector(' + JSON.stringify(search) + ')')) {
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
    }
    await view.waitFor('!document.querySelector("dialog[open]")', 'Scene Information closed');
    return {snapshot, started};
}

async function measureHighlight(view, treeName) {
    await view.fill('input[aria-label="Search Hierarchy"]', treeName);
    const selector = '[role="treeitem"][data-key="tree-f03-0001"]';
    const query = JSON.stringify(selector);
    await view.evaluate(`(() => {
        window.worldQualificationSelection = null;
        const onClick = event => {
            const row = event.target.closest(${query});
            if (!row) return;
            document.removeEventListener('click', onClick, true);
            const started = performance.now();
            const expires = started + 6000;
            function whenSelected() {
                if (row.getAttribute('aria-selected') === 'true') {
                    window.worldQualificationSelection = {ms: performance.now() - started};
                } else if (performance.now() >= expires) {
                    window.worldQualificationSelection = {error: 'The Hierarchy highlight did not update'};
                } else {
                    requestAnimationFrame(whenSelected);
                }
            }
            requestAnimationFrame(whenSelected);
        };
        document.addEventListener('click', onClick, true);
        return true;
    })()`);
    await view.click(selector);
    const receipt = await view.waitFor('window.worldQualificationSelection', 'the Hierarchy selection highlight');
    if (receipt.error) throw new Error(receipt.error);
    assert.equal((await view.invoke('editor_snapshot')).selection[0], 'tree-f03-0001');
    return receipt.ms;
}

async function sampleBoundary(view, pid, boundary, releasePosition, world, run) {
    await view.click('workspace-toolbar button', {label: 'Play'});
    const started = await view.waitFor(
        invoke + '("editor_viewport_editor_state").then(s => s.game_status?.resident_regions?.includes("cell-f03") &&' +
        's.region_streaming?.route_focus?.grounded === true && s.game_status)', 'Greatwood supported Play pose');
    await view.send('Page.bringToFront');
    let native;
    const focusDeadline = performance.now() + 5000;
    while (!native) {
        try {
            native = await nativeKey(pid, 'menu-focus');
        } catch (error) {
            if (performance.now() >= focusDeadline || !String(error.message).includes('in the foreground')) throw error;
            await delay(150);
        }
    }
    await nativeKey(pid, 'click', Math.round(native.width / 2), Math.round(native.height / 2));

    const samples = [];
    const start = performance.now();
    let pressed = false;
    try {
        await nativeKey(pid, 'route-down');
        pressed = true;
        while (performance.now() - start < 30_000) {
            const [interaction, status] = await view.evaluate('Promise.all([' +
                invoke + '("editor_viewport_editor_state"), ' + viewportStatus + '])');
            const game = interaction.game_status;
            const focus = interaction.region_streaming?.route_focus;
            if (status.error) throw new Error(status.error);
            assert.equal(game?.run_id, started.run_id, 'The world must keep the same Play run at the seam');
            assert.equal(game.scene_id, world);
            assert.equal(game.scene_generation, started.scene_generation);
            if (focus) {
                const z = focus.position[2];
                const sample = {
                    ms: performance.now() - start, z, tick: focus.tick, grounded: focus.grounded,
                    resident: game.resident_regions, gpuFrameMs: status.gpu_time_ms,
                    gpuSceneAssetBytes: interaction.world_gpu_asset_bytes ?? null
                };
                samples.push(sample);
                if (z < boundary - 1) {
                    assert.ok(sample.resident.includes(nextCell) && sample.grounded,
                        'The actor entered the next cell with missing geometry or ground');
                }
                if (z < releasePosition && !sample.resident.includes(initialCell)) break;
            }
            await delay(30);
        }
    } finally {
        if (pressed) await nativeKey(pid, 'route-up');
        run.samples = samples;
    }

    assert.ok(samples.at(-1)?.z < releasePosition && !samples.at(-1)?.resident.includes(initialCell),
        'The player must leave the prior cell’s release distance');
    const seam = samples.filter(sample => Math.abs(sample.z - boundary) <= 5);
    assert.ok(seam.some(sample => sample.z >= boundary) && seam.some(sample => sample.z < boundary),
        'Capture observations on each side of the seam');
    const gpu = seam.map(sample => sample.gpuFrameMs).filter(Number.isFinite);
    run.seamGpuFrameMs = gpu.length ? Math.max(...gpu) : null;
    run.seamViewportPollGapMs = Math.max(...seam.slice(1).map((sample, index) => sample.ms - seam[index].ms));
    run.gpuSceneAssetBytes = samples.at(-1)?.gpuSceneAssetBytes;
    Object.assign(run, await memory(view, pid));
    await view.click('workspace-toolbar button', {label: 'Stop'});
    await view.waitFor(invoke + '("editor_snapshot").then(s => s.mode === "edit")', 'Edit after boundary run');
}

test('measure packaged Greatwood first/warm scene visits, selection, and repeated boundary passes', {
    skip: process.platform !== 'win32' || !packageDirectory || !fixture || !count
        ? 'Set the Greatwood manifest, Windows package, D: output root and GAME_ENGINE_WORLD_QUALIFICATION_RUNS' : false,
    timeout: Math.max(count, 1) * 170_000,
}, async () => {
    assert.ok(isAbsolute(fixture), 'Choose the absolute external Greatwood manifest');
    const fixtureBytes = await readFile(fixture);
    const authored = JSON.parse(fixtureBytes);
    const world = authored.startup_scene_id;
    const from = authored.world_regions.find(entry => entry.world === world && entry.scene === initialCell);
    const into = authored.world_regions.find(entry => entry.world === world && entry.scene === nextCell);
    assert.ok(from && into && from.bounds.min[2] === into.bounds.max[2], 'Greatwood F03 and E03 must share their Z edge');
    const boundary = from.bounds.min[2];
    const assetRoot = join(dirname(fixture), 'assets');
    const targetAsset = authored.scenes.find(scene => scene.id === initialCell).asset_path;
    const worldAsset = authored.scenes.find(scene => scene.id === world).asset_path;
    const document = JSON.parse(await readFile(join(assetRoot, targetAsset), 'utf8'));
    const targetName = document.entities.find(entity => entity.key === 'tree-f03-0001')?.name;
    assert.ok(targetName, 'The F03 document must include the benchmark tree');
    const assetHashes = await payloadHashes(assetRoot);
    const fixtureSha256 = hash(JSON.stringify([hash(fixtureBytes), assetHashes]));
    const buildSha256 = hash(await readFile(join(packageDirectory, 'game-engine-editor.exe')));
    const report = {
        schemaVersion: 1, fixture, fixtureSha256, fixtureManifestSha256: hash(fixtureBytes), assets: assetHashes,
        packageDirectory, buildSha256, measurementCount: count, phase,
        startedAt: new Date().toISOString(),
        machine: {
            platform: process.platform, release: release(), version: version(),
            cpu: cpus()[0]?.model, logicalCores: cpus().length, physicalMemoryBytes: totalmem()
        },
        method: {
            firstVisit: 'First visit to this scene in a new Editor process. Windows filesystem cache is uncontrolled.',
            repeatedVisit: 'Return to the same cell in the same Editor process after returning to the world.',
            open: 'Time from project open or confirming a scene in Scene Information to its matching native Present.',
            highlight: 'Time from WebView click to the Hierarchy selection highlight, including its next animation frame.',
            frame: 'An observed native GPU frame duration at the crossing, if supported. Queued/polled frames may be missed.',
            pollGap: 'Observed variance between boundary status polls, which also includes harness and IPC overhead.',
            webViewGap: 'Longest visible requestAnimationFrame interval sampled during opening.',
            breakdown: 'Native scene_load log phases matched by the request ID of the presented frame.',
            memory: 'Editor process working set, WebView JavaScript heap, and streamed logical GPU scene assets tracked separately. Each boundary pass records Play after retirement and comparison memory after Stop.',
        },
        runs: [],
    };
    let root;
    let manifest;
    const startSample = (scenario, cacheState, trial, viewport) => {
        const record = {scenario, cacheState, trial, viewport, buildSha256, fixtureSha256};
        report.runs.push(record);
        return record;
    };
    const executeSample = async (record, task) => {
        try {
            await task();
        } catch (error) {
            record.failure = String(error);
            throw error;
        }
    };
    try {
        for (let trial = 1; trial <= count; trial++) {
            let trialRoot;
            await withEditor('greatwood-load-qualification', async ({view, root: currentRoot, project, pid}) => {
                trialRoot = currentRoot;
                if (!manifest) {
                    root = currentRoot;
                    await cp(dirname(fixture), project, {
                        recursive: true, force: false, errorOnExist: true,
                        filter: path => !/\.(exe|pdb)$/i.test(path),
                    });
                    manifest = join(project, 'project.json');
                    assert.deepEqual(await readFile(manifest), fixtureBytes);
                }
                const viewport = {
                    devicePixelRatio: await view.evaluate('devicePixelRatio'),
                    cssWidth: width,
                    cssHeight: height
                };
                await view.resize(width, height);
                viewport.devicePixelRatioOverride = await view.evaluate('devicePixelRatio');
                const projectOpen = startSample('open-project', 'first-visit', trial, viewport);
                await executeSample(projectOpen, async () => {
                    const start = performance.now();
                    const opened = await view.invoke('editor_open_project', {
                        manifestPath: manifest, expectedRevision: null, discardUnsaved: false,
                    });
                    assert.equal(opened.active_scene_id, world);
                    await view.evaluate('location.replace("/editor"); true');
                    await view.waitFor('document.querySelector("editor-workspace")', 'workspace mounted');
                    const status = await waitForScene(view, opened);
                    projectOpen.openToPresentMs = performance.now() - start;
                    projectOpen.nativeViewport = {width: status.width, height: status.height};
                    projectOpen.nativeRequestId = status.scene_load.request_id;
                    Object.assign(projectOpen, await memory(view, pid));
                });

                for (const cacheState of ['first-visit', 'repeated-visit']) {
                    if (cacheState === 'repeated-visit') await waitForScene(view, (await switchScene(view, world, worldAsset)).snapshot);
                    const open = startSample('open-cell', cacheState, trial, viewport);
                    await executeSample(open, async () => {
                        await beginFrameGaps(view);
                        try {
                            const {snapshot, started} = await switchScene(view, initialCell, targetAsset);
                            const status = await waitForScene(view, snapshot);
                            open.openToPresentMs = performance.now() - started;
                            open.nativeViewport = {width: status.width, height: status.height};
                            open.nativeRequestId = status.scene_load.request_id;
                        } finally {
                            open.peakMainThreadFrameGapMs = await finishFrameGaps(view);
                        }
                        open.selectionToHighlightMs = await measureHighlight(view, targetName);
                        Object.assign(open, await memory(view, pid));
                    });
                }

                if (phase === 'loads') return;
                await waitForScene(view, (await switchScene(view, world, worldAsset)).snapshot);
                const baseline = await memory(view, pid);
                for (const cacheState of ['first-visit', 'repeated-visit']) {
                    const seam = startSample('cross-boundary', cacheState, trial, viewport);
                    await executeSample(seam, async () => {
                        await sampleBoundary(view, pid, boundary, boundary - from.release_distance, world, seam);
                        seam.memoryBeforePlay = baseline;
                        seam.memoryAfterStop = await memory(view, pid);
                        seam.nativeWorkingSetChangeBytes = seam.memoryAfterStop.nativeWorkingSetBytes - baseline.nativeWorkingSetBytes;
                    });
                }
            }, {openSample: false}).finally(async () => {
                if (trialRoot) {
                    try {
                        await attachNativePhases(report.runs.filter(run => run.trial === trial), trialRoot);
                    } catch (error) {
                        (report.diagnostics ??= []).push({
                            trial,
                            message: 'Could not correlate native logs: ' + String(error)
                        });
                    }
                }
            });
        }
    } finally {
        report.summary = summarizeByBuildAndCacheState(report.runs);
        report.largestNativePhase = report.summary.flatMap(group => {
            const phases = Object.entries(group.measurements)
                .filter(([metric, measurement]) => /^native.*Ms$/.test(metric) && measurement.samples >= 2)
                .sort(([, left], [, right]) => right.p50 - left.p50);
            return phases.length ? [{
                scenario: group.scenario, cacheState: group.cacheState,
                metric: phases[0][0], ...phases[0][1]
            }] : [];
        });
        if (root) {
            const path = join(root, 'world-load-qualification.json');
            await writeFile(path, JSON.stringify(report, null, 2) + '\n');
            console.log('Greatwood qualification evidence at ' + path);
        }
    }
});
