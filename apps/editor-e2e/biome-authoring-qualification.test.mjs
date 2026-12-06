import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {
    camera, catalog, canopyStates, choose, deriveDrainage, east, field, generated, mask, modelPath, openBiomes, openProject,
    openScene, panel, readCells, readScene, rebuildCanopy, regenerate, save, saveRule, setField, snapshot, toggle,
    toggleCell, verifyGenerated, west, world, writeFixture,
} from './biome-qualification-support.mjs';

const execute = promisify(execFile);
const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const configured = process.platform === 'win32' && packageDirectory && outputRoot;
test('Native biome rules regenerate two cells and keep a promoted plant through reopening and independent export', {
    skip: configured ? false : 'Set the packaged Editor and output path on a Windows test desktop',
    timeout: 260_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'biome-authoring-'));
    const projectRoot = join(evidence, 'source');
    const manifest = await writeFixture(projectRoot);
    const assets = join(projectRoot, 'assets');
    let firstRule, secondRule, before, regenerated, kept, moved, updatedCanopies, drainage;
    await withEditor('biome-authoring-edit', async ({view}) => {
        await openProject(view, manifest);
        drainage = await deriveDrainage(view, assets);
        await openBiomes(view);
        firstRule = await saveRule(view, assets, {seed: 2909, density: .16});
        await choose(view, 'Target', 'cells');
        await toggleCell(view, west);
        await toggleCell(view, east);
        await toggle(view, 'Replace saved exclusion areas');
        await view.click(panel + ' button', {label: 'Add Exclusion Area'});
        await setField(view, 'Exclusion 1 minimum X', mask.min_xz[0]);
        await setField(view, 'Exclusion 1 minimum Z', mask.min_xz[1]);
        await setField(view, 'Exclusion 1 maximum X', mask.max_xz[0]);
        await setField(view, 'Exclusion 1 maximum Z', mask.max_xz[1]);
        await regenerate(view, [east, west]);
        await save(view);
        before = await readCells(assets);
        verifyGenerated(before, firstRule, [west, east]);
        assert.ok(before[west].some(item => item.key === 'manual-tree' && !item.biome_provenance));

        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => !s.project.biome_assignments?.length)', 'one Undo restores both biome cells');
        await save(view);
        for (const entities of Object.values(await readCells(assets))) assert.ok(entities.every(entity => !entity.biome_provenance));
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(snapshot + '.then(s => s.project.biome_assignments?.length === 2)', 'one Redo restores both biome cells');
        await save(view);
        assert.deepEqual(await readCells(assets), before);

        await rebuildCanopy(view, west);
        await rebuildCanopy(view, east);
        const fresh = await canopyStates(view);
        assert.equal(fresh[west], 'current');
        assert.equal(fresh[east], 'current');

        kept = generated(before[west], firstRule)[0];
        await openScene(view, west);
        await view.click(`scene-entities-panel [role="treeitem"][data-key=${JSON.stringify(kept.key)}]`);
        await view.waitFor(snapshot + `.then(s => s.selection.includes(${JSON.stringify(kept.key)}))`, 'selected generated plant');
        await openBiomes(view);
        await view.click(panel + ' button', {label: 'Keep as Manual'});
        await view.waitFor(snapshot + `.then(s => s.document.entities.some(e => e.key === ${JSON.stringify(kept.key)} && !e.biome_provenance))`,
            'the selected plant promoted to manual');
        const scale = 'inspector-panel input[aria-label="Scale X"]';
        await view.click('inspector-panel button', {label: 'Link Scale axes'});
        await view.fill(scale, '1.25');
        await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
        moved = await view.waitFor(snapshot + `.then(s => {
            const transform = s.document.entities.find(e => e.key === ${JSON.stringify(kept.key)})?.transform;
            return s.transaction === null && transform?.scale.every(axis => Math.abs(axis - 1.25) < 0.0001) && transform;
        })`, 'the committed scale of the manually edited plant');
        await openScene(view, world);
        await openBiomes(view);
        await choose(view, 'Rule revision', firstRule.revision);
        await choose(view, 'Target', 'cells');
        await toggleCell(view, west);
        await regenerate(view, [west]);
        await save(view);
        regenerated = await readCells(assets);
        assert.deepEqual(regenerated[east], before[east], 'Regenerating West preserves East exactly');
        const manual = regenerated[west].find(item => item.key === kept.key);
        assert.ok(manual && !manual.biome_provenance);
        assert.deepEqual(manual.transform, moved);
        assert.ok(generated(regenerated[west], firstRule).some(item => before[west].some(previous => previous.key === item.key)),
            'Unchanged candidate placements keep their stable identity');
        const stale = await canopyStates(view);
        assert.equal(stale[west], 'stale');
        assert.equal(stale[east], 'current');
        await rebuildCanopy(view, west);

        await openBiomes(view);
        await view.click(panel + ' button', {label: 'New Biome Rule'});
        secondRule = await saveRule(view, assets, {seed: 5917, density: .125, minMoisture: .3});
        assert.notEqual(secondRule.stable, firstRule.stable);
        await choose(view, 'Target', 'cells');
        await toggleCell(view, west, false);
        await toggleCell(view, east);
        await choose(view, 'Drainage field', drainage.id);
        await regenerate(view, [east]);
        await save(view);
        const afterSecond = await readCells(assets);
        assert.deepEqual(afterSecond[west], regenerated[west]);
        assert.deepEqual(generated(afterSecond[east], firstRule), generated(regenerated[east], firstRule));
        verifyGenerated(afterSecond, secondRule, [east]);
        assert.ok(generated(afterSecond[east], secondRule).every(plant => plant.transform.position[2] > 0),
            'The moisture filter confines the new rule to the wet strip below the bank');
        const isolated = await canopyStates(view);
        assert.equal(isolated[west], 'current');
        assert.equal(isolated[east], 'stale');
        await rebuildCanopy(view, east);
        await save(view);
        regenerated = await readCells(assets);
        updatedCanopies = (await view.invoke('editor_snapshot')).project.world_lods;
    }, {openSample: false});

    let installation;
    await withEditor('biome-authoring-reopen', async ({view}) => {
        await openProject(view, manifest);
        await openBiomes(view);
        await choose(view, 'Rule revision', firstRule.revision);
        await view.waitFor(`(${field('Seed', 'input')})?.value === "2909"`, 'the first saved rule values');
        await choose(view, 'Rule revision', secondRule.revision);
        await view.waitFor(`(${field('Seed', 'input')})?.value === "5917"`, 'the second saved rule values');
        assert.deepEqual(await readCells(assets), regenerated);
        assert.deepEqual(await canopyStates(view), {[east]: 'current', [west]: 'current'});
        const {revision} = await view.invoke('editor_snapshot');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const original = join(assets, modelPath);
        const withheld = original + '.qa-aside';
        await rename(original, withheld);
        try {
            const response = await view.evaluate(`window.__TAURI_INTERNALS__.invoke("editor_prepare_project_build", ` +
                `${JSON.stringify({expectedRevision: revision, destination})}).then(() => null, error => String(error))`);
            assert.match(response ?? '', /plant\.glb|palette|model/i, 'Export rejects a missing biome model');
        } finally {
            await rename(withheld, original);
        }
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        const packaged = join(installation.path, 'assets');
        assert.deepEqual(await readCells(packaged), regenerated);
        const index = await catalog(packaged);
        for (const revision of [firstRule.revision, secondRule.revision]) {
            assert.ok(index.some(entry => entry.kind === 'biome_rule' && entry.id === revision));
        }
        assert.ok(index.some(entry => entry.kind === 'terrain_drainage' && entry.id === drainage.id));
        const map = await readScene(packaged, world);
        for (const canopy of updatedCanopies) {
            const object = map.entities.find(entity => entity.key === canopy.proxy);
            const path = object.components.find(component => component.data.kind === 'mesh_renderer').data.model_path;
            assert.ok((await readFile(join(packaged, path))).length > 100);
        }
    }, {openSample: false});

    const original = await realpath(projectRoot);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));
    const player = await verifyPlayer(installation.path, evidence, regenerated);
    await writeFile(join(evidence, 'biome-authoring-report.json'), JSON.stringify({firstRule, secondRule, drainage: drainage.id, kept: kept.key,
        counts: Object.fromEntries(Object.entries(regenerated).map(([cell, entities]) => [cell, entities.length])),
        updatedCanopies, player, exportPath: installation.path}, null, 2) + '\n');
    console.log('Biome authoring qualification evidence: ' + evidence);
});

async function verifyPlayer(installation, evidence, cells) {
    const executable = join(installation, 'game.exe');
    assert.ok((await readFile(executable)).equals(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const cwd = join(evidence, 'independent-player');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all(Object.values(paths).map(path => mkdir(path, {recursive: true})));
    const run = await execute(executable, ['--smoke-test'], {cwd, timeout: 45_000, windowsHide: true, env: {...process.env, ...paths}});
    assert.match(run.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    const startup = run.stdout.trim();
    if (!screenshotLayer) return {startup, resolvedFoliage: null};
    assert.ok(isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    const frames = join(evidence, 'player-frames');
    await mkdir(frames);
    const tracer = join(evidence, 'biome-player-playtrace.json');
    const child = spawn(executable, ['--record-playtrace', tracer], {cwd, windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'],
        env: {...process.env, ...paths, VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
            VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-63', ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1',
            ENGINE_METRICS: '0'}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('exit', code => resolve({code}));
    });
    const log = createInterface({input: child.stderr});
    let lastResidency = null;
    log.on('line', line => {
        const sample = /^\[Debug\] \[world_route_replay\] (\{.*\}) \(.*\)$/.exec(line);
        if (sample) lastResidency = JSON.parse(sample[1]);
    });
    const deliver = async action => {
        const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', nativePointer, String(child.pid), executable, action], {timeout: 6000, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
    };
    try {
        const rendered = await captureFoliage(frames, cells, child, () => deliver('player-route-focus'));
        await writeFile(join(evidence, 'standalone-biome-lod.ppm'), rendered.bytes);
        const deadline = Date.now() + 2000;
        while (!lastResidency?.resident_regions.includes(west) && Date.now() < deadline) await delay(75);
        assert.equal(lastResidency?.scene_id, world);
        assert.deepEqual(lastResidency?.resident_regions, [west]);
        await deliver('player-route-close');
        const exit = await Promise.race([exited, delay(24_000, {timeout: true}, {ref: false})]);
        assert.deepEqual(exit, {code: 0}, 'The standalone Player exits normally after its scoped WM_CLOSE');
        const trace = JSON.parse(await readFile(tracer, 'utf8'));
        assert.equal(trace.schema_version, 4);
        assert.deepEqual(trace.actions[0], {type: 'command', command: {type: 'start_play'}});
        const ticks = trace.actions.filter(action => action.type === 'tick').reduce((sum, action) => sum + action.count, 0);
        assert.ok(ticks >= lastResidency.focus.tick, 'Clean exit flushes the latest observed simulation tick');
        return {startup, resolvedFoliage: rendered.samples, residency: lastResidency, recordedTicks: ticks, exitCode: exit.code};
    } finally {
        log.close();
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
    }
}

async function captureFoliage(directory, cells, child, focus) {
    const deadline = Date.now() + 20_000;
    const westPlants = cells[west].filter(entity => entity.biome_provenance);
    const eastPlants = cells[east].filter(entity => entity.biome_provenance);
    assert.ok(westPlants.length >= 2 && eastPlants.length >= 2);
    let last = null;
    let checked = -1;
    while (Date.now() < deadline && child.exitCode === null && child.pid !== undefined) {
        const frames = (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name))
            .map(name => parseInt(name, 10)).filter(index => index > checked).sort((a, b) => b - a);
        for (const index of frames) {
            const bytes = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const [width, height] = [Number(header[1]), Number(header[2])];
            if (bytes.length !== header[0].length + width * height * 3) continue;
            if (checked === -1) await focus();
            checked = index;
            const image = {width, height, pixels: bytes.subarray(header[0].length)};
            const counts = countCellColors(image);
            const near = detectPlacements(image, westPlants, .22, 'red');
            const far = detectPlacements(image, eastPlants, 2.8, 'green');
            last = {index, width, height, counts, near, far};
            if (near.length >= 2 && far.length >= 2 && counts.west.red >= 300 && counts.east.green >= 300 &&
                counts.west.green <= 15 && counts.east.red <= 15) {
                return {bytes, samples: last};
            }
            break;
        }
        await delay(85);
    }
    throw new Error('Expected detailed West plants and the distant East canopy in the same installed Player frame. Last sample: ' + JSON.stringify(last));
}

function colorOf(pixels, index) {
    const r = pixels[index], g = pixels[index + 1], b = pixels[index + 2];
    if (r > g + 42 && r > b + 42) return 'red';
    if (g > r + 15 && g > b + 15) return 'green';
    return null;
}

function countCellColors({width, height, pixels}) {
    const counts = {west: {red: 0, green: 0}, east: {red: 0, green: 0}};
    const edge = Math.round(width * .11), middle = Math.round(width * .5), border = Math.round(width * .075);
    for (let row = Math.round(height * .12); row < Math.round(height * .86); row++) {
        for (let col = edge; col < width - edge; col++) {
            if (Math.abs(col - middle) <= border) continue;
            const color = colorOf(pixels, (row * width + col) * 3);
            if (color) counts[col < middle ? 'west' : 'east'][color]++;
        }
    }
    return counts;
}

function detectPlacements({width, height, pixels}, plants, relativeHeight, color) {
    const [cx, cy, cz] = camera.position;
    const cosine = Math.cos(camera.pitch), sine = Math.sin(camera.pitch);
    const matches = [];
    for (const {key, transform} of plants) {
        const [x, ground, z] = transform.position;
        const y = ground + relativeHeight * transform.scale[1];
        const depth = (y - cy) * sine - (z - cz) * cosine;
        const focal = height / (2 * Math.tan(camera.vertical_fov / 2) * depth);
        const column = Math.round(width / 2 + (x - cx) * focal);
        const row = Math.round(height / 2 - ((y - cy) * cosine + (z - cz) * sine) * focal);
        if (column < 5 || column >= width - 5 || row < 5 || row >= height - 5) continue;
        let count = 0;
        for (let dy = -5; dy <= 5; dy++) for (let dx = -5; dx <= 5; dx++) {
            if (colorOf(pixels, ((row + dy) * width + column + dx) * 3) === color) count++;
        }
        if (count >= 28) matches.push({key, column, row, count});
    }
    return matches;
}
