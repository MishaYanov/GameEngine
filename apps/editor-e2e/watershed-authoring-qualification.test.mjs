import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, writeFile} from 'node:fs/promises';
import {isAbsolute, join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const panel = 'editor-water-tools';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const status = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const terrainId = '2c214389-f78e-4022-a2f6-103f087e1200';
const outlets = [[0, 0], [8, 4]];
const catalogPath = 'asset-catalog.json';
const scenePath = 'scenes/watershed.json';

test('Native watershed preview and erosion publish two terrain revisions and matching drainage', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 150_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'watershed-authoring-'));
    const source = join(evidence, 'source');
    const {manifest, initial} = await writeFixture(source);
    const root = join(source, 'assets');
    const frames = join(evidence, 'scene-frames');
    await mkdir(frames);
    let revised, report;
    await withEditor('watershed-edit', async ({view}) => {
        await openProject(view, manifest);
        await view.click(panel + ' button', {label: 'Water and Watershed'});
        await choose(view, 'Workflow', 'watershed');
        await choose(view, 'Terrain tile', initial[0].key);
        for (const [index, [column, row]] of outlets.entries()) {
            await view.click(panel + ' button', {label: 'Add Outlet'});
            await setNumber(view, `Outlet ${index + 1} column`, column);
            await setNumber(view, `Outlet ${index + 1} row`, row);
        }
        await view.invoke('editor_viewport_action', {action: {type: 'orient', orientation: 'top'}});
        await view.invoke('editor_viewport_action', {action: {type: 'frame_selection'}});
        await view.invoke('editor_viewport_action', {action: {type: 'set_grid', visible: false}});
        await delay(120);
        const surface = await view.waitFor(status + '.then(s => s.visible && !s.error && s.draw_calls >= 2 && s)', 'both native terrain tiles');
        const before = await capture(frames, join(evidence, 'watershed-before.ppm'), surface);
        const baseline = await preview(view, 0);
        assert.match(baseline, /peak accumulation 24, 45 discharged/);
        await delay(120);
        const overlay = await capture(frames, join(evidence, 'watershed-drainage.ppm'), surface, before.index);
        let changedPixels = 0;
        for (let index = 0; index < before.data.length; index += 3) {
            if ([0, 1, 2].some(channel => before.data[index + channel] !== overlay.data[index + channel])) changedPixels++;
        }
        assert.ok(changedPixels > 60, 'Drainage preview draws the field in the native Scene');
        await view.click(panel + ' button', {label: 'Cancel Preview'});
        await view.waitFor(`!document.querySelector(${JSON.stringify(panel + ' [role="status"]')})`, 'the canceled drainage outline');
        assert.deepEqual(terrain(await view.invoke('editor_snapshot')), initial);
        assert.equal((await readCatalog(root)).length, 2);

        await view.click(panel + ' input[type="checkbox"]');
        await setNumber(view, 'Talus angle', 20);
        await setNumber(view, 'Strength', .5);
        await setNumber(view, 'Iterations', 3);
        const eroded = await preview(view, 2);
        assert.match(eroded, /peak accumulation 23, 45 discharged/);
        assert.deepEqual(terrain(await view.invoke('editor_snapshot')), initial);
        await view.click(panel + ' button', {label: 'Commit Watershed'});
        const committed = await view.waitFor(snapshot + '.then(s => {' +
            'const tiles = s.document.entities.filter(entity => entity.terrain_tile); ' +
            `return tiles.length === 2 && tiles.every(tile => !${JSON.stringify(initial.map(tile => tile.id))}.includes(tile.terrain_tile.settings.asset_id)) && s;})`,
        'both erosion tile revisions');
        revised = terrain(committed);
        const applied = await inspectDrainage(root, revised);
        await verifyEditedHeights(root, initial, revised);

        await view.click('workspace-toolbar button', {label: 'Undo'});
        await waitForTerrain(view, initial, 'Undo restores both prior tile revisions');
        assert.deepEqual(await inspectDrainage(root, revised), applied, 'The archived derived record remains intact');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await waitForTerrain(view, revised, 'Redo restores the matching terrain revisions');
        const {revision} = await view.invoke('editor_snapshot');
        const saved = await view.invoke('editor_save_all', {expectedRevision: revision});
        assert.ok(!saved.dirty && !saved.project_dirty && saved.scenes.every(scene => !scene.dirty));
        report = {baseline, eroded, changedPixels, applied};
    }, {openSample: false, environment: {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-63'}});

    await withEditor('watershed-reopen', async ({view}) => {
        await openProject(view, manifest);
        await waitForTerrain(view, revised, 'reopened eroded terrain');
        assert.deepEqual(await inspectDrainage(root, revised), report.applied);
    }, {openSample: false});
    await writeFile(join(evidence, 'watershed-authoring-report.json'), JSON.stringify({initial, revised, ...report}, null, 2) + '\n');
    console.log('Watershed authoring qualification evidence: ' + evidence);
});

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await mkdir(join(assets, 'scenes'), {recursive: true});
    const initial = [0, 1].map(gridX => ({key: `slope-${gridX}`, id: `2c214389-f78e-4022-a2f6-103f087e120${gridX + 1}`}));
    const records = await Promise.all(initial.map(async ({id}, gridX) => {
        const bytes = Buffer.alloc(67 + 25 * 8 + 16);
        bytes.write('GETT', 0, 'ascii');
        bytes.writeUInt16LE(1, 4);
        bytes.write(terrainId, 6, 'ascii');
        bytes.writeInt32LE(gridX, 42);
        bytes.writeUInt32LE(5, 50);
        bytes.writeUInt32LE(5, 54);
        bytes.writeFloatLE(1, 58);
        bytes.writeFloatLE(1, 62);
        for (let z = 0; z < 5; z++) for (let x = 0; x < 5; x++) {
            const globalX = gridX * 4 + x;
            const height = (globalX <= 4 ? globalX + z : 8 - globalX + 4 - z) * .12
                + (globalX === 4 && z === 2 ? 3.5 : 0);
            const sample = z * 5 + x;
            bytes.writeFloatLE(height, 67 + sample * 4);
            bytes[67 + 25 * 4 + 16 + sample * 4] = 255;
        }
        const path = `terrain-${id}.terrain-tile`;
        await writeFile(join(assets, path), bytes);
        return {id, path, kind: 'terrain_tile', revision: 1, bytes: bytes.length, fingerprint: digest(bytes)};
    }));
    const entities = initial.map(({key, id}, index) => ({key, name: `Slope ${index + 1}`, active: true,
        transform: {position: [index * 4, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}, components: [{
            id: 'terrain', schema_version: 1, enabled: true, data: {kind: 'terrain_tile',
                settings: {asset_id: id, max_walkable_slope_degrees: 45, interaction: {}}},
        }]}));
    const manifest = join(root, 'project.json');
    await Promise.all([
        writeFile(join(assets, catalogPath), JSON.stringify({schema_version: 1, assets: records})),
        writeFile(join(assets, scenePath), JSON.stringify({schema_version: 8, bindings: {}, entities, lights: [],
            camera: {position: [4, 9, 12], pitch: -.72, yaw: 0, vertical_fov: .85, near: .1, far: 100}})),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: 'Watershed Qualification', fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: 'watershed', behaviors: [], scenes: [{id: 'watershed', asset_path: scenePath}]})),
    ]);
    return {manifest, initial};
}

async function openProject(view, manifestPath) {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Watershed Qualification")', 'watershed workspace');
    await view.resize(1420, 840);
    await view.waitFor(status + '.then(s => s.visible && !s.error && s.draw_calls >= 2)', 'terrain viewport');
}

function field(label, tag) {
    return `Array.from(document.querySelectorAll("${panel} ${tag}")).find(c => ` +
        `c.getAttribute("aria-label") === ${JSON.stringify(label)} || c.closest("label")?.firstChild?.textContent?.trim() === ${JSON.stringify(label)})`;
}

async function choose(view, label, value) {
    const control = field(label, 'select');
    await view.waitFor(`(() => {const c = ${control}; return !!c && !c.matches(':disabled') && ` +
        `Array.from(c.options).some(option => option.value === ${JSON.stringify(value)} && !option.disabled);})()`, label);
    await view.evaluate(`(() => {const c = ${control}; c.value = ${JSON.stringify(value)}; ` +
        'c.dispatchEvent(new Event("input", {bubbles:true})); c.dispatchEvent(new Event("change", {bubbles:true}));})()');
}

async function setNumber(view, label, value) {
    await view.waitFor(`!!(${field(label, 'input')})`, label);
    await view.evaluate(`(${field(label, 'input')}).dataset.watershedTestInput = ${JSON.stringify(label)}`);
    await view.fill(`${panel} input[data-watershed-test-input=${JSON.stringify(label)}]`, String(value));
}

async function preview(view, count) {
    await view.click(panel + ' button', {label: 'Preview Watershed'});
    return view.waitFor(`(() => {const text = document.querySelector('${panel} [role="status"]')?.textContent.trim(); ` +
        `return text?.includes('9 × 5 samples') && text.includes('${count} changed tiles') && text;})()`, `watershed preview affecting ${count} terrain tiles`);
}

function terrain(state) {
    return state.document.entities.filter(entity => entity.terrain_tile).sort((a, b) => a.key.localeCompare(b.key))
        .map(entity => ({key: entity.key, id: entity.terrain_tile.settings.asset_id}));
}

function waitForTerrain(view, records, description) {
    const expected = JSON.stringify(Object.fromEntries(records.map(record => [record.key, record.id])));
    return view.waitFor(snapshot + '.then(s => Object.entries(' + expected + ').every(([key,id]) => ' +
        's.document.entities.find(entity => entity.key === key)?.terrain_tile?.settings.asset_id === id))', description);
}

async function readCatalog(root) {
    return JSON.parse(await readFile(join(root, catalogPath), 'utf8')).assets;
}

async function inspectDrainage(root, revised) {
    const catalog = await readCatalog(root);
    const entry = catalog.find(asset => asset.kind === 'terrain_drainage');
    assert.deepEqual(entry.dependencies, revised.map(record => record.id));
    const bytes = await readFile(join(root, entry.path));
    assert.equal(bytes.length, entry.bytes);
    assert.equal(digest(bytes), entry.fingerprint);
    assert.equal(bytes.toString('ascii', 0, 4), 'GEWD');
    assert.equal(bytes.readUInt16LE(4), 1);
    assert.equal(bytes.toString('ascii', 6, 42), terrainId);
    assert.deepEqual([bytes.readUInt32LE(50), bytes.readUInt32LE(54), bytes.readUInt32LE(58), bytes.readUInt32LE(62)], [5, 5, 2, 1]);
    assert.deepEqual([bytes[74], bytes.readFloatLE(75), bytes.readFloatLE(79), bytes.readUInt16LE(83)], [1, 20, .5, 3]);
    assert.equal(bytes.readUInt32LE(85), outlets.length);
    const outletOffset = 89 + 68 * revised.length;
    assert.deepEqual(outlets.map((_, index) => [bytes.readUInt32LE(outletOffset + index * 8), bytes.readUInt32LE(outletOffset + index * 8 + 4)]), outlets);
    const directionOffset = outletOffset + outlets.length * 8;
    const accumulationOffset = directionOffset + 45;
    assert.equal(bytes.length, accumulationOffset + 45 * 4);
    assert.deepEqual([bytes[directionOffset], bytes[directionOffset + 44]], [9, 9]);
    const discharge = [bytes.readUInt32LE(accumulationOffset), bytes.readUInt32LE(accumulationOffset + 44 * 4)];
    assert.deepEqual(discharge, [23, 22], 'The compiled drainage field reaches both intended outlets');
    for (const [index, {id}] of revised.entries()) {
        const start = 89 + index * 68;
        assert.equal(bytes.toString('ascii', start, start + 36), id);
        assert.equal(bytes.toString('hex', start + 36, start + 68), catalog.find(asset => asset.id === id).fingerprint);
    }
    return {id: entry.id, fingerprint: entry.fingerprint, bytes: entry.bytes, dependencies: entry.dependencies, discharge};
}

async function verifyEditedHeights(root, initial, revised) {
    const catalog = await readCatalog(root);
    const heights = async records => Promise.all(records.map(async ({id}) => {
        const bytes = await readFile(join(root, catalog.find(asset => asset.id === id).path));
        return Array.from({length: 25}, (_, index) => bytes.readFloatLE(67 + index * 4));
    }));
    const [base, result] = await Promise.all([heights(initial), heights(revised)]);
    assert.ok(result[0][14] < base[0][14], 'Erosion reduces the steep seam crest');
    for (let row = 0; row < 5; row++) {
        assert.equal(result[0][row * 5 + 4], result[1][row * 5]);
        for (let tile = 0; tile < 2; tile++) {
            const outside = row * 5 + tile * 4;
            assert.equal(result[tile][outside], base[tile][outside]);
        }
    }
    for (let tile = 0; tile < 2; tile++) {
        assert.deepEqual(result[tile].slice(0, 5), base[tile].slice(0, 5));
        assert.deepEqual(result[tile].slice(20), base[tile].slice(20));
    }
}

async function capture(directory, output, surface, previous = -1) {
    const deadline = Date.now() + 5000;
    while (Date.now() < deadline) {
        const files = (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name))
            .map(name => parseInt(name, 10)).filter(index => index > previous).sort((a, b) => b - a);
        for (const index of files) {
            const frame = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(frame.toString('ascii', 0, 120));
            if (!header || Number(header[1]) !== surface.width || Number(header[2]) !== surface.height) continue;
            if (frame.length !== header[0].length + surface.width * surface.height * 3) continue;
            await writeFile(output, frame);
            return {index, data: frame.subarray(header[0].length)};
        }
        await delay(70);
    }
    throw new Error('No complete watershed Vulkan frame for ' + output);
}

function digest(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}
