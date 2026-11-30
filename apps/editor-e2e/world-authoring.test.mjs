import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {cp, readFile, rename, writeFile} from 'node:fs/promises';
import {dirname, isAbsolute, join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const fixture = process.env.GAME_ENGINE_WORLD_FIXTURE;
const options = {
    skip: process.platform !== 'win32' || !packageDirectory || !fixture
        ? 'Set the Windows package, QA output root, and external GAME_ENGINE_WORLD_FIXTURE manifest' : false,
    timeout: 150_000,
};
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const status = invoke + '("editor_viewport_status")';
const state = invoke + '("editor_viewport_editor_state")';
const snapshot = invoke + '("editor_snapshot")';

async function hash(path) {
    return createHash('sha256').update(await readFile(path)).digest('hex');
}

function waitForScene(view, sceneId) {
    return view.waitFor(status + '.then(s => {' +
        'if (s.error) throw new Error(s.error); ' +
        'return s.visible && s.draw_calls > 0 && s.scene_load?.stage === "presented" && ' +
        's.scene_load.scene_id === ' + JSON.stringify(sceneId) + ' && s; })',
        'first native frame for ' + sceneId);
}

async function measure(run, key, task) {
    const start = performance.now();
    const result = await task();
    run.timingsMs[key] = Math.round(performance.now() - start);
    return result;
}

test('a partitioned forest frames at native perspective scale and plays after resize', options, () =>
    withEditor('world-native-framing', async ({view, root}) => {
        assert.ok(isAbsolute(fixture), 'Choose an absolute external world manifest');
        const originalRoot = dirname(fixture);
        const project = join(root, 'project');
        await cp(originalRoot, project, {
            recursive: true, force: false, errorOnExist: true,
            filter: path => !/\.(exe|pdb)$/i.test(path),
        });
        const manifest = join(project, 'project.json');
        const authored = JSON.parse(await readFile(manifest, 'utf8'));
        assert.ok(authored.world_regions.length >= 30, 'The fixture must exercise a large partitioned world');
        const run = {
            fixture, editorPackage: packageDirectory,
            editorSha256: await hash(join(packageDirectory, 'game-engine-editor.exe')),
            timingsMs: {}, viewport: {},
        };
        const world = authored.startup_scene_id;
        const originalHash = await hash(manifest);
        try {
            await view.resize(1440, 900);
            const opened = await measure(run, 'openWorld', async () => {
                const result = await view.invoke('editor_open_project', {
                    manifestPath: manifest, expectedRevision: null, discardUnsaved: false,
                });
                await view.evaluate('location.replace("/editor"); true');
                await view.waitFor('document.querySelector("editor-workspace")', 'world workspace');
                return result;
            });
            assert.equal(opened.active_scene_id, world);
            run.viewport.scene = await measure(run, 'firstSceneFrame', () => waitForScene(view, world));
            const camera = await view.evaluate(state);
            run.camera = camera;
            assert.equal(camera.settings.projection, 'perspective');
            assert.equal(camera.settings.view, 'scene');
            assert.ok(camera.camera_distance > 1_000, 'Expected whole-world Editor camera frame');
            await view.capture(join(root, 'scene-shell.png'));
            await view.resize(1080, 720);
            await measure(run, 'startPlay', async () => {
                await view.click('workspace-toolbar button', {label: 'Play'});
                await view.waitFor(snapshot + '.then(s => s.mode === "play")', 'native Play mode');
            });
            run.viewport.game = await measure(run, 'residentGameFrame', async () => {
                await view.waitFor(state + '.then(s => s.settings.view === "game" && ' +
                    's.game_status?.resident_regions?.length > 0)', 'resident playable forest cells');
                return view.waitFor(status + '.then(s => s.error ? Promise.reject(new Error(s.error)) : ' +
                    's.visible && s.draw_calls > 0 && s)', 'native Game frame');
            });
            await view.capture(join(root, 'game-shell.png'));
            await view.click('workspace-toolbar button', {label: 'Stop'});
            assert.equal(await hash(manifest), originalHash);
        } catch (error) {
            run.failure = String(error);
            throw error;
        } finally {
            await writeFile(join(root, 'world-authoring-report.json'), JSON.stringify(run, null, 2) + '\n');
        }
    }, {openSample: false}));


async function mapTab(view) {
    await view.click('[role="tab"]', {label: 'World'});
    await view.waitFor('document.querySelector("editor-world-map")', 'World Map');
}

async function doubleClick(view, selector) {
    const point = await view.waitFor('(() => {' +
        'const button = document.querySelector(' + JSON.stringify(selector) + ');' +
        'if (!button || !button.getClientRects().length) return null;' +
        'button.scrollIntoView({block: "nearest"}); const rect = button.getBoundingClientRect();' +
        'const x = rect.left + rect.width / 2, y = rect.top + rect.height / 2;' +
        'return button.contains(document.elementFromPoint(x, y)) ? {x, y} : null; })()', selector);
    for (const clickCount of [1, 2]) {
        await view.send('Input.dispatchMouseEvent', {type: 'mousePressed', button: 'left', clickCount, ...point});
        await view.send('Input.dispatchMouseEvent', {type: 'mouseReleased', button: 'left', clickCount, ...point});
    }
}

test('World Map opens and frames a cell, previews its neighbor, and plays from the marked point', options, () =>
    withEditor('world-map-authoring', async ({view, root}) => {
        const project = join(root, 'project');
        await cp(dirname(fixture), project, {
            recursive: true, force: false, errorOnExist: true,
            filter: path => !/\.(exe|pdb)$/i.test(path),
        });
        const manifest = join(project, 'project.json');
        const authored = JSON.parse(await readFile(manifest, 'utf8'));
        const world = authored.startup_scene_id;
        const scene = 'cell-f03';
        const adjacent = 'cell-e03';
        const scenePath = join(project, 'assets', authored.scenes.find(item => item.id === scene).asset_path);
        const before = await hash(scenePath);
        const run = {editorPackage: packageDirectory, timingsMs: {}, viewport: {}};

        try {
            await view.resize(1440, 900);
            await view.invoke('editor_open_project', {
                manifestPath: manifest, expectedRevision: null, discardUnsaved: false,
            });
            await view.evaluate('location.replace("/editor"); true');
            await waitForScene(view, world);
            await mapTab(view);
            const mapCell = 'editor-world-map .map-cell[data-cell="' + scene + '"]';
            await view.click(mapCell);
            await measure(run, 'openCellToPresent', async () => {
                await view.click('editor-world-map button', {label: 'Open Selected Cell'});
                run.viewport.cell = await waitForScene(view, scene);
            });

            const firstTree = '[role="treeitem"][data-key="tree-f03-0001"]';
            const unframed = await view.waitFor(state + '.then(s => s.camera_distance > 100 && s)', 'whole-cell camera frame');
            run.unframedDistance = unframed.camera_distance;
            await view.evaluate('window.worldFramingEvents = []; for (const type of ["click","dblclick"]) ' +
                'document.addEventListener(type, event => { const row = event.target.closest("[role=treeitem]");' +
                'if (row) window.worldFramingEvents.push({type, key: row.dataset.key, count: event.detail,' +
                'disabled: row.disabled, target: String(event.target.className)}); }, true); true');
            await measure(run, 'doubleClickToFrame', async () => {
                await doubleClick(view, firstTree);
                run.hierarchyEvents = await view.evaluate('window.worldFramingEvents');
                run.camera = await view.waitFor(state + '.then(s => s.camera_distance < ' +
                    (unframed.camera_distance / 2) + ' && s)', 'framed tree in the native viewport');
            });
            const framed = await view.evaluate(snapshot);
            assert.equal(framed.active_scene_id, scene);
            await view.click('button', {label: 'Show Neighbors'});
            run.neighbors = await measure(run, 'prepareNeighborPreview', () =>
                view.waitFor(state + '.then(s => s.neighbor_preview?.loaded?.includes("' +
                    adjacent + '") && s.neighbor_preview)', 'edge-adjacent read-only scene'));
            assert.equal((await view.evaluate(snapshot)).active_scene_id, scene);

            await mapTab(view);
            await view.click(mapCell);
            await measure(run, 'playFromHere', async () => {
                await view.click('editor-world-map button', {label: 'Play From Here'});
                await view.waitFor(snapshot + '.then(s => s.mode === "play" && s.active_scene_id === "' +
                    scene + '")', 'temporary Play preserving the authored cell');
                run.viewport.play = await view.waitFor(state + '.then(s => s.game_status?.resident_regions' +
                    '?.includes("' + scene + '") && s.focus_position && s)', 'playable region at the marked point');
            });
            await view.click('workspace-toolbar button', {label: 'Stop'});
            await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s.active_scene_id === "' +
                scene + '")', 'original edit scope restored');
            assert.equal(await hash(scenePath), before);
            await view.capture(join(root, 'world-map-shell.png'));
        } catch (error) {
            run.failure = String(error);
            run.lastCamera = await view.evaluate(state).catch(() => null);
            run.lastSelection = await view.evaluate(snapshot + '.then(s => s.selection)').catch(() => null);
            if (run.lastSelection?.length === 1) {
                run.directFrame = await view.invoke('editor_viewport_action', {
                    action: {type: 'frame_selection'},
                }).catch(error => ({error: String(error)}));
            }
            throw error;
        } finally {
            await writeFile(join(root, 'world-map-report.json'), JSON.stringify(run, null, 2) + '\n');
        }
    }, {openSample: false}));

test('World streaming identifies a failed cell and retries it without restarting Play', options, () =>
    withEditor('world-streaming-retry', async ({view, root, project}) => {
        await cp(dirname(fixture), project, {
            recursive: true, force: false, errorOnExist: true,
            filter: path => !/\.(exe|pdb)$/i.test(path),
        });
        const manifest = join(project, 'project.json');
        const authored = JSON.parse(await readFile(manifest, 'utf8'));
        const cell = 'cell-e03';
        const source = join(project, 'assets', authored.scenes.find(scene => scene.id === cell).asset_path);
        const aside = source + '.qa-aside';
        const report = {cell, editorPackage: packageDirectory};
        let moved = false;
        try {
            await view.resize(1440, 900);
            await view.invoke('editor_open_project', {
                manifestPath: manifest, expectedRevision: null, discardUnsaved: false,
            });
            await view.evaluate('location.replace("/editor"); true');
            await waitForScene(view, authored.startup_scene_id);
            await rename(source, aside);
            moved = true;
            await view.click('workspace-toolbar button', {label: 'Play'});
            report.failureEvent = await view.waitFor(state + '.then(s => s.region_streaming?.events.find(' +
                'event => event.scene_id === "' + cell + '" && event.phase === "failed"))', 'the failed E03 load');
            assert.match(report.failureEvent.error, /cell-e03/i);
            report.runId = (await view.evaluate(state)).region_streaming.run_id;
            await mapTab(view);

            await rename(aside, source);
            moved = false;
            await view.click('editor-world-streaming-monitor button', {label: 'Retry ' + cell});
            report.recovered = await view.waitFor(state + '.then(s => s.game_status?.resident_regions?.includes("' +
                cell + '") && s.region_streaming)', 'E03 back in the same Play run');
            assert.equal(report.recovered.run_id, report.runId);
            await view.click('workspace-toolbar button', {label: 'Stop'});
        } catch (error) {
            report.testFailure = String(error);
            throw error;
        } finally {
            if (moved) await rename(aside, source);
            await writeFile(join(root, 'world-streaming-retry-report.json'), JSON.stringify(report, null, 2) + '\n');
        }
    }, {openSample: false}));
