import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {
    camera, catalog, choose, east, field, generated, openBiomes, openProject, openScene, panel as biome,
    readCells, readScene, regenerate, save, saveRule, setField, snapshot, toggle, toggleCell, west, world,
} from './biome-qualification-support.mjs';
import {
    clay, digest, name, pattern, pondElevation, pondPoints, readVerifiedAsset, riverPoints, terrainIds,
    terrainSamples, verifyRuralRoute, verifyTerrainSeam, writeRuralSettlement,
} from './rural-settlement-fixture.mjs';
import {traverseInstalledTerrain} from './terrain-traversal-fixture.mjs';

const execution = promisify(execFile);
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const layer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && root && layer;
const terrain = 'editor-terrain-tools';
const water = 'editor-water-tools';
const viewportState = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const viewportStatus = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const outlets = [[0, 3], [12, 4]];
const trailExclusion = [.1, -4, 1.9, 4];

test('Gate B rural settlement authors terrain, water and seeded vegetation and repeats the grounded route in Player', {
    skip: configured ? false : 'Set the Windows Editor package, output root and Vulkan screenshot layer',
    timeout: 330_000,
}, async () => {
    assert.ok(isAbsolute(root) && isAbsolute(layer));
    await readFile(join(layer, 'VkLayer_screenshot.json'));
    await mkdir(root, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(root), 'rural-settlement-'));
    const source = join(evidence, 'source');
    const manifest = await writeRuralSettlement(source);
    const assets = join(source, 'assets');
    let terrainEvidence, drainage, surfaces, planting;
    await withEditor('rural-authoring', async ({view, pid}) => {
        await openProject(view, manifest, name);
        terrainEvidence = await sculptAndPaint(view, pid, assets);
        drainage = await erodeAndDrain(view, assets, terrainEvidence.painted);
        surfaces = await authorWater(view, assets);
        planting = await authorVegetation(view, assets, drainage.applied.id);
        await save(view);
    }, {openSample: false});

    const directory = join(evidence, 'editor-frames');
    await mkdir(directory);
    let installation, editor;
    await withEditor('rural-reopen-play-export', async ({view, pid}) => {
        await openProject(view, manifest, name);
        assert.deepEqual(await readCells(assets), planting.documents);
        const sourceWorld = await readScene(assets, world);
        assertTerrainRecords(sourceWorld, drainage.tiles);
        assertWaterRecords(sourceWorld, surfaces);
        await openBiomes(view);
        await choose(view, 'Rule revision', planting.rule.revision);
        await view.waitFor(`(${field('Seed', 'input')})?.value === "${planting.rule.seed}"`, 'saved planting seed');
        await view.click(biome + ' button', {label: 'Biomes'});
        editor = await traverseEditor(view, pid, directory, evidence);
        const after = await view.invoke('editor_snapshot');
        assert.ok(!after.dirty && !after.project_dirty, 'The walk leaves the authored settlement intact');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: after.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const packaged = join(installation.path, 'assets');
        assert.deepEqual(await readCells(packaged), planting.documents);
        assertTerrainRecords(await readScene(packaged, world), drainage.tiles);
        assertWaterRecords(await readScene(packaged, world), surfaces);
        assert.deepEqual(await terrainSamples(packaged, drainage.tiles), await terrainSamples(assets, drainage.tiles));
        for (const [id, kind] of [[drainage.applied.id, 'terrain_drainage'], [surfaces.river.id, 'water_recipe'],
            [surfaces.pond.id, 'water_recipe'], [planting.rule.revision, 'biome_rule']]) {
            const [installed, original] = await Promise.all([readVerifiedAsset(packaged, id, kind), readVerifiedAsset(assets, id, kind)]);
            assert.deepEqual(installed.bytes, original.bytes);
            assert.deepEqual(installed.entry.dependencies, original.entry.dependencies);
        }
    }, {openSample: false, environment: screenshotEnvironment(directory)});

    const checkedSource = await realpath(source);
    assert.equal(relative(evidence, checkedSource), 'source');
    await rename(checkedSource, join(evidence, 'source-unavailable'));
    const playerPath = join(installation.path, 'game.exe');
    const playerHash = digest(await readFile(playerPath));
    assert.equal(playerHash, digest(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const playerFrames = join(evidence, 'player-frames');
    await mkdir(playerFrames);
    const player = await traverseInstalledTerrain(installation.path, evidence, {
        independentWorkingDirectory: true, environment: screenshotEnvironment(playerFrames),
        beforeMove: () => captureSurfaces(playerFrames, evidence, 'player'),
        reachedSlope: focus => focus.position[2] < -2.75, checkRoute: verifyRuralRoute,
    });
    assert.ok(Math.abs(player.stopped.position[2] - editor.stopped.position[2]) < .15);
    const trace = JSON.parse(await readFile(join(evidence, 'terrain-player-playtrace.json'), 'utf8'));
    assert.ok(Number.isInteger(trace.schema_version) && trace.schema_version >= 4);
    await writeFile(join(evidence, 'rural-settlement-report.json'), JSON.stringify({
        terrain: terrainEvidence, drainage, surfaces,
        vegetation: {rule: planting.rule, kept: planting.kept, clearing: planting.clearing, counts: planting.counts},
        editor, player, hashes: {player: playerHash, project: digest(await readFile(join(installation.path, 'project.json')))},
        traceSchema: trace.schema_version, installation: installation.path,
    }, null, 2) + '\n');
    console.log('Rural settlement qualification evidence: ' + evidence);
});

async function sculptAndPaint(view, pid, assets) {
    await view.click(terrain + ' button', {label: 'Terrain'});
    const selected = await view.invoke('editor_snapshot');
    const original = tileRecords(selected);
    assert.deepEqual(original.map(tile => tile.id), terrainIds);
    await view.invoke('editor_execute_incremental', {request: {expected_revision: selected.revision,
        command: {type: 'select', keys: original.map(tile => tile.key)}}});
    await view.waitFor(viewportStatus + '.then(s => s.visible && !s.error && s.scene_load?.stage === "presented")', 'terrain has arrived');
    for (const action of [{type: 'orient', orientation: 'top'}, {type: 'frame_selection'}, {type: 'set_tool', tool: 'hand'},
        {type: 'set_grid', visible: false}, {type: 'set_colliders', visible: false}, {type: 'set_show_vertices', visible: false}]) {
        await view.invoke('editor_viewport_action', {action});
    }
    await setField(view, 'Radius', 1.65, terrain);
    await setField(view, 'Strength', .24, terrain);
    await stroke(view, pid);
    const sculpted = await waitForTileChange(view, original);
    await choose(view, 'Operation', 'paint', terrain);
    await choose(view, 'Paint layer', clay.id, terrain);
    await setField(view, 'Strength', 1, terrain);
    await stroke(view, pid);
    const painted = await waitForTileChange(view, sculpted);
    const [base, raised, colored] = await Promise.all([original, sculpted, painted].map(tiles => terrainSamples(assets, tiles)));
    for (const samples of [base, raised, colored]) verifyTerrainSeam(samples);
    for (let index = 0; index < base.length; index++) {
        assert.ok(raised[index].heights.some((height, sample) => height > base[index].heights[sample] + .005));
        assert.deepEqual(colored[index].heights, raised[index].heights);
        assert.ok(colored[index].weights.some(weights => weights[1] > 128));
        assert.ok(colored[index].weights.some(weights => weights[0] === 255));
    }
    await view.click(terrain + ' button', {label: 'Terrain'});
    return {original, sculpted, painted};
}

async function stroke(view, pid) {
    const revision = (await view.invoke('editor_snapshot')).revision;
    await view.click(terrain + ' button', {label: 'Begin Stroke'});
    await view.waitFor(viewportState + '.then(s => s.terrain_brush?.phase === "aiming")', 'terrain brush targeting');
    const native = await nativeEditorInput(pid, 'info');
    await nativeEditorInput(pid, 'click', Math.round(native.width / 2), Math.round(native.height / 2));
    const preview = await view.waitFor(viewportState + '.then(s => s.terrain_brush?.phase === "ready" && s.terrain_brush)', 'native brush preview');
    assert.equal(preview.affected_tiles, 2);
    assert.ok(preview.affected_samples > 2);
    assert.equal((await view.invoke('editor_snapshot')).revision, revision);
    await view.click(terrain + ' button', {label: 'Commit Stroke'});
}

function tileRecords(state) {
    return state.document.entities.filter(item => item.terrain_tile).map(item => ({key: item.key, id: item.terrain_tile.settings.asset_id}))
        .sort((a, b) => a.key.localeCompare(b.key));
}

async function waitForTileChange(view, before) {
    const originals = JSON.stringify(before.map(tile => tile.id));
    return tileRecords(await view.waitFor(snapshot + '.then(s => {const tiles = s.document.entities.filter(e => e.terrain_tile); ' +
        `return tiles.length === 2 && tiles.every(e => !${originals}.includes(e.terrain_tile.settings.asset_id)) && s;})`,
    'both terrain tiles publish new revisions'));
}

async function erodeAndDrain(view, assets, painted) {
    await view.click(water + ' button', {label: 'Water and Watershed'});
    await choose(view, 'Workflow', 'watershed', water);
    await choose(view, 'Terrain tile', painted[0].key, water);
    for (const [index, [column, row]] of outlets.entries()) {
        await view.click(water + ' button', {label: 'Add Outlet'});
        await setField(view, `Outlet ${index + 1} column`, column, water);
        await setField(view, `Outlet ${index + 1} row`, row, water);
    }
    const preview = async changed => {
        await view.click(water + ' button', {label: 'Preview Watershed'});
        return view.waitFor(`(() => {const text = document.querySelector('${water} [role="status"]')?.textContent;
            return text?.includes('13 × 9 samples') && text.includes('${changed} changed tiles') && text.trim();})()`, 'watershed preview result');
    };
    const revision = (await view.invoke('editor_snapshot')).revision;
    const baseline = await preview(0);
    await view.click(water + ' button', {label: 'Cancel Preview'});
    await view.waitFor(`!document.querySelector('${water} [role="status"]')`, 'drainage preview canceled');
    await view.click(water + ' input[type="checkbox"]');
    for (const [label, value] of [['Talus angle', 35], ['Strength', .09], ['Iterations', 1]]) await setField(view, label, value, water);
    const proposed = await preview(2);
    assert.equal((await view.invoke('editor_snapshot')).revision, revision);
    await view.click(water + ' button', {label: 'Commit Watershed'});
    const tiles = await waitForTileChange(view, painted);
    const [before, after] = await Promise.all([terrainSamples(assets, painted), terrainSamples(assets, tiles)]);
    verifyTerrainSeam(after);
    for (const [index, samples] of after.entries()) {
        assert.ok(samples.heights.some((height, position) => Math.abs(height - before[index].heights[position]) > .002));
        assert.deepEqual(samples.weights, before[index].weights, 'Erosion retains authored paint weights');
    }
    const derived = (await catalog(assets)).find(item => item.kind === 'terrain_drainage');
    const {entry, bytes} = await readVerifiedAsset(assets, derived?.id, 'terrain_drainage');
    assert.deepEqual(entry.dependencies, tiles.map(tile => tile.id));
    assert.equal(bytes.toString('ascii', 0, 4), 'GEWD');
    assert.deepEqual([bytes[74], bytes.readUInt16LE(83), bytes.readUInt32LE(85)], [1, 1, outlets.length]);
    for (const [index, tile] of after.entries()) {
        const start = 89 + index * 68;
        assert.equal(bytes.toString('ascii', start, start + 36), tile.id);
        assert.equal(bytes.toString('hex', start + 36, start + 68), tile.fingerprint);
    }
    const outletStart = 89 + tiles.length * 68;
    const directionStart = outletStart + outlets.length * 8;
    const accumulationStart = directionStart + 13 * 9;
    const discharge = outlets.map(([column, row], index) => {
        assert.deepEqual([bytes.readUInt32LE(outletStart + index * 8), bytes.readUInt32LE(outletStart + index * 8 + 4)], [column, row]);
        const sample = row * 13 + column;
        assert.equal(bytes[directionStart + sample], 9);
        return bytes.readUInt32LE(accumulationStart + 4 * sample);
    });
    assert.ok(discharge.every(count => count > 0));
    return {tiles, baseline, proposed, applied: {id: entry.id, fingerprint: entry.fingerprint, discharge}};
}

async function authorWater(view, assets) {
    await choose(view, 'Workflow', 'water', water);
    await choose(view, 'Shape', 'river', water);
    await commonWater(view, 'Mill River', pattern.id);
    await waterPoints(view, riverPoints, ['X', 'Y', 'Z', 'Width', 'Speed']);
    const river = await commitWater(view, 'Mill River');
    const flow = await readWater(assets, river.id);
    assert.deepEqual(flow.entry.dependencies, [pattern.id]);
    assert.equal(flow.recipe.shape.kind, 'river');
    assert.deepEqual(flow.recipe.shape.points.map(point => [...point.position, point.width, point.speed]), riverPoints);

    await choose(view, 'Water surface', '', water);
    await view.waitFor(`!!(${field('Name', 'input', water)})`, 'the new water surface form');
    await choose(view, 'Shape', 'body', water);
    await commonWater(view, 'Still Pool', '');
    await setField(view, 'Elevation', pondElevation, water);
    await waterPoints(view, pondPoints, ['X', 'Z']);
    const pond = await commitWater(view, 'Still Pool');
    const basin = await readWater(assets, pond.id);
    assert.notEqual(pond.key, river.key);
    assert.deepEqual(basin.recipe.shape, {kind: 'body', elevation: pondElevation, boundary: pondPoints});
    await view.click(water + ' button', {label: 'Water and Watershed'});
    return {river: {...river, fingerprint: flow.entry.fingerprint}, pond: {...pond, fingerprint: basin.entry.fingerprint}};
}

async function commonWater(view, label, texture) {
    for (const [fieldName, value] of Object.entries({Name: label, 'Origin X': 0, 'Origin Y': 0, 'Origin Z': 0,
        Red: .04, Green: .31, Blue: .95, Opacity: .76})) await setField(view, fieldName, value, water);
    await choose(view, 'Surface pattern', texture, water);
}

async function waterPoints(view, points, axes) {
    for (const [index, values] of points.entries()) {
        if (!await view.evaluate(`!!(${field(`Point ${index + 1} X`, 'input', water)})`)) {
            await view.click(water + ' button', {label: 'Add Point'});
        }
        for (const [axis, value] of axes.entries()) await setField(view, `Point ${index + 1} ${value}`, values[axis], water);
    }
    assert.equal(await view.evaluate(`!!(${field(`Point ${points.length + 1} X`, 'input', water)})`), false);
}

async function commitWater(view, label) {
    const revision = (await view.invoke('editor_snapshot')).revision;
    await view.click(water + ' button', {label: 'Preview Water Surface'});
    await view.waitFor(`Array.from(document.querySelectorAll('${water} button')).some(button =>
        button.textContent.trim() === 'Commit Water Surface' && !button.matches(':disabled'))`, 'water preview ready');
    assert.equal((await view.invoke('editor_snapshot')).revision, revision);
    await view.click(water + ' button', {label: 'Commit Water Surface'});
    const entity = await view.waitFor(snapshot + `.then(s => s.document.entities.find(e => e.name === ${JSON.stringify(label)}
        && e.water_surface?.enabled))`, 'authored water surface ' + label);
    return {key: entity.key, id: entity.water_surface.settings.asset_id};
}

async function readWater(root, id) {
    const {entry, bytes} = await readVerifiedAsset(root, id, 'water_recipe');
    return {entry, recipe: JSON.parse(bytes.toString('utf8'))};
}

async function authorVegetation(view, assets, drainageId) {
    await openBiomes(view);
    const rule = await saveRule(view, assets, {seed: 8051, density: .44, minElevation: -.2, minMoisture: 0});
    await choose(view, 'Target', 'cells');
    await choose(view, 'Drainage field', drainageId);
    await toggleCell(view, west);
    await toggleCell(view, east);
    await toggle(view, 'Replace saved exclusion areas');
    await addPlantingExclusion(view, 1, trailExclusion);
    await regenerate(view, [east, west]);
    await save(view);
    const original = await readCells(assets);
    for (const [cell, entities] of Object.entries(original)) {
        const plants = generated(entities, rule);
        assert.ok(plants.length >= 2, `Seeded vegetation for ${cell}`);
        assert.ok(plants.every(entity => entity.transform.position[0] < .1 || entity.transform.position[0] >= 1.9));
    }
    const [manual, cleared] = generated(original[west], rule);
    const kept = manual.key;
    await openScene(view, west);
    // An expanded landscape tool hides the Hierarchy while keeping its state mounted.
    if (await view.evaluate(`!!document.querySelector('${biome} button[aria-expanded="true"]')`)) {
        await view.click(biome + ' button', {label: 'Biomes'});
    }
    await view.waitFor('document.querySelector("scene-entities-panel [role=tree]")?.getClientRects().length', 'the west cell Hierarchy');
    await view.click(`scene-entities-panel [role="treeitem"][data-key=${JSON.stringify(kept)}]`);
    await view.waitFor(snapshot + `.then(s => s.selection.includes(${JSON.stringify(kept)}))`, 'selected planted tree');
    await openBiomes(view);
    await view.click(biome + ' button', {label: 'Keep as Manual'});
    await view.waitFor(snapshot + `.then(s => s.document.entities.some(e => e.key === ${JSON.stringify(kept)} && !e.biome_provenance))`,
        'plant promoted to manual');
    await view.click('inspector-panel button', {label: 'Link Scale axes'});
    await view.fill('inspector-panel input[aria-label="Scale X"]', '1.25');
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    const edited = await view.waitFor(snapshot + `.then(s => {
        const item = s.document.entities.find(e => e.key === ${JSON.stringify(kept)});
        return !s.transaction && item?.transform.scale.every(value => Math.abs(value - 1.25) < .0001) && item.transform;})`, 'manual plant scale');
    await openScene(view, world);
    await openBiomes(view);
    await choose(view, 'Rule revision', rule.revision);
    await choose(view, 'Target', 'cells');
    await choose(view, 'Drainage field', drainageId);
    await toggleCell(view, west);
    await toggleCell(view, east, false);
    const [x, , z] = cleared.transform.position;
    const clearing = {key: cleared.key, bounds: [x - .1, z - .1, x + .1, z + .1]};
    await toggle(view, 'Replace saved exclusion areas');
    await addPlantingExclusion(view, 1, trailExclusion);
    await addPlantingExclusion(view, 2, clearing.bounds);
    await regenerate(view, [west]);
    await save(view);
    const documents = await readCells(assets);
    assert.deepEqual(documents[east], original[east], 'Regenerating one cell preserves its neighbor');
    const retained = documents[west].find(item => item.key === kept);
    assert.ok(retained && !retained.biome_provenance);
    assert.deepEqual(retained.transform, edited);
    assert.ok(documents[west].every(item => item.key !== clearing.key), 'The new clearing removes its generated plant');
    assert.deepEqual(documents[west].find(item => item.key === 'manual-tree'), original[west].find(item => item.key === 'manual-tree'));
    const counts = Object.fromEntries(Object.entries(documents).map(([cell, entities]) => [cell, generated(entities, rule).length]));
    return {documents, rule, kept, clearing, counts};
}

async function addPlantingExclusion(view, number, bounds) {
    await view.click(biome + ' button', {label: 'Add Exclusion Area'});
    for (const [index, label] of ['minimum X', 'minimum Z', 'maximum X', 'maximum Z'].entries()) {
        await setField(view, `Exclusion ${number} ${label}`, bounds[index]);
    }
}

function assertTerrainRecords(document, tiles) {
    for (const {key, id} of tiles) {
        const component = document.entities.find(entity => entity.key === key)?.components.find(record => record.data.kind === 'terrain_tile');
        assert.ok(component?.enabled);
        assert.equal(component.data.settings.asset_id, id);
    }
}

function assertWaterRecords(document, surfaces) {
    for (const {key, id} of Object.values(surfaces)) {
        const component = document.entities.find(entity => entity.key === key)?.components.find(record => record.data.kind === 'water_surface');
        assert.ok(component?.enabled);
        assert.equal(component.data.settings.asset_id, id);
    }
}

async function nativeEditorInput(pid, action, ...args) {
    const {stdout} = await execution(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
        '-B', nativePointer, String(pid), join(packageDirectory, 'game-engine-editor.exe'), action, ...args.map(String),
    ], {timeout: 5000, windowsHide: true});
    const output = JSON.parse(stdout);
    assert.equal(output.pid, pid);
    return output;
}

async function traverseEditor(view, pid, frames, evidence) {
    const earlier = (await frameIndices(frames)).at(-1) ?? -1;
    const sample = () => view.evaluate(viewportState + `.then(s => s.region_streaming?.route_focus && ({
        focus: s.region_streaming.route_focus, run_id: s.region_streaming.run_id, scene_id: s.game_status?.scene_id,
        scene_generation: s.game_status?.scene_generation, residents: s.game_status?.resident_regions,
    }))`);
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(viewportState + '.then(s => s.settings.view === "game" && s.region_streaming?.route_focus?.grounded)', 'grounded Editor Play');
    const size = await view.waitFor(viewportStatus + '.then(s => s.visible && !s.error && s.water_draw_calls === 2 && s)',
        'Editor submits the river and pool');
    const presentation = await captureSurfaces(frames, evidence, 'editor-play', earlier, size);
    const route = [];
    let pressed = false;
    try {
        const native = await nativeEditorInput(pid, 'menu-focus');
        await nativeEditorInput(pid, 'click', Math.round(native.width / 2), Math.round(native.height / 2));
        const started = await sample();
        await nativeEditorInput(pid, 'route-down');
        pressed = true;
        let slopeTick;
        const deadline = performance.now() + 12_000;
        while (performance.now() < deadline) {
            const current = await sample();
            assert.ok(current?.focus);
            route.push(current);
            if (current.focus.position[2] < -2.75) slopeTick ??= current.focus.tick;
            if (slopeTick !== undefined && current.focus.tick >= slopeTick + 60) break;
            await delay(35);
        }
        const stopped = route.at(-1);
        assert.ok(slopeTick !== undefined && stopped.focus.tick >= slopeTick + 60, 'Attempted the upper slope for one second');
        verifyRuralRoute(started, stopped, route);
        await writeFile(join(evidence, 'rural-editor-route.json'), JSON.stringify({schema_version: 1, started, observations: route}, null, 2));
        return {presentation, stopped: stopped.focus, observations: route.length, residents: stopped.residents};
    } finally {
        try {
            if (pressed) await nativeEditorInput(pid, 'route-up');
        } finally {
            await view.click('workspace-toolbar button', {label: 'Stop'});
            await view.waitFor(snapshot + '.then(s => s.mode === "edit")', 'Editor Play stopped');
        }
    }
}

function screenshotEnvironment(directory) {
    return {VK_LAYER_PATH: layer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: directory, VK_SCREENSHOT_FRAMES: '0-179'};
}

async function frameIndices(directory) {
    return (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name)).map(name => parseInt(name, 10)).sort((a, b) => a - b);
}

async function captureSurfaces(frames, evidence, label, earlier = -1, size = null) {
    const first = await waitFrame(frames, earlier, size);
    await delay(450);
    const second = await waitFrame(frames, first.index, first);
    const samples = {};
    const points = {river: [3, -.375, -.5], pool: [-4.65, pondElevation, -.5], bridge: [1, .5, -.5]};
    for (const [name, point] of Object.entries(points)) {
        const before = pixelsAt(first, point), after = pixelsAt(second, point);
        const mean = [0, 1, 2].map(channel => before.reduce((sum, pixel) => sum + pixel[channel], 0) / before.length);
        const changed = before.filter((pixel, index) => pixel.some((value, channel) => Math.abs(value - after[index][channel]) > 2)).length;
        samples[name] = {mean, changed, total: before.length};
    }
    await Promise.all([writeFile(join(evidence, label + '-first.ppm'), first.bytes), writeFile(join(evidence, label + '-later.ppm'), second.bytes)]);
    for (const name of ['river', 'pool']) {
        assert.ok(samples[name].mean[2] > samples[name].mean[0] + 22, `${label} ${name} is visible: ${JSON.stringify(samples[name])}`);
    }
    assert.ok(samples.river.changed > 15, `${label} river flows: ${JSON.stringify(samples.river)}`);
    assert.ok(samples.pool.changed <= 4, `${label} pool stays still`);
    assert.ok(Math.abs(samples.bridge.mean[2] - samples.bridge.mean[0]) < 18 && samples.bridge.changed <= 4,
        `${label} opaque bridge occludes the blue surface`);
    return {frames: [first.index, second.index], width: first.width, height: first.height, samples};
}

async function waitFrame(directory, earlier, size) {
    const deadline = performance.now() + 12_000;
    while (performance.now() < deadline) {
        const indices = (await frameIndices(directory)).filter(index => index > earlier).reverse();
        for (const index of indices) {
            const bytes = await readFile(join(directory, index + '.ppm'));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]), height = Number(header[2]);
            if (size && (size.width !== width || size.height !== height)) continue;
            if (width < 320 || height < 240 || bytes.length !== header[0].length + width * height * 3) continue;
            return {index, width, height, bytes, pixels: bytes.subarray(header[0].length)};
        }
        await delay(45);
    }
    throw new Error('No matching complete native frame in ' + directory);
}

function pixelsAt({width, height, pixels}, [x, y, z]) {
    const [cx, cy, cz] = camera.position;
    const cosine = Math.cos(camera.pitch), sine = Math.sin(camera.pitch);
    const depth = (y - cy) * sine - (z - cz) * cosine;
    const focal = height / (2 * Math.tan(camera.vertical_fov / 2) * depth);
    const column = Math.round(width / 2 + (x - cx) * focal);
    const row = Math.round(height / 2 - ((y - cy) * cosine + (z - cz) * sine) * focal);
    assert.ok(column >= 6 && column < width - 6 && row >= 6 && row < height - 6);
    const patch = [];
    for (let dy = -6; dy <= 6; dy++) for (let dx = -6; dx <= 6; dx++) {
        const offset = ((row + dy) * width + column + dx) * 3;
        patch.push(pixels.subarray(offset, offset + 3));
    }
    return patch;
}
