import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {
    expectedBaseTriangles, expectedHiddenLanterns, expectedVariantTriangles, visibleHudAnchor,
    visibleLanternPosition, writeMeshVisibilityFixture,
} from './mesh-visibility-fixture.mjs';

const execute = promisify(execFile);
const root = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const layer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && root && layer;
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const referenceTriangles = 1 + (expectedHiddenLanterns + 1) * expectedBaseTriangles;
const optimizedTriangles = 1 + expectedVariantTriangles;

test('Native mesh detail and conservative occlusion preserve visible pixels and installed Player parity', {
    skip: configured ? false : 'Requires the Windows Editor package and Vulkan screenshot layer',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(root) && isAbsolute(layer));
    await readFile(join(layer, 'VkLayer_screenshot.json'));
    await mkdir(root, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(root), 'mesh-visibility-'));
    const source = join(evidence, 'source');
    const fixture = await writeMeshVisibilityFixture(source, false);
    await authorVisibility(fixture);
    const destination = join(evidence, 'export');
    await mkdir(destination);
    const baseline = await editorCapture(evidence, fixture, false);
    const optimized = await editorCapture(evidence, fixture, true, destination);
    assert.equal(baseline.stats.occluded_entities, 0);
    assert.equal(baseline.stats.lod_entities, 0);
    assert.equal(baseline.stats.triangles, referenceTriangles);
    assert.equal(optimized.stats.occluded_entities, expectedHiddenLanterns);
    assert.equal(optimized.stats.lod_entities, 1);
    assert.equal(optimized.stats.triangles, optimizedTriangles);
    assert.ok(optimized.stats.occlusion_cells > 0 && !optimized.stats.occlusion_budget_exhausted);
    assertPixelsMatch(baseline.pixels, optimized.pixels);
    const editorDifferences = await compareFramePixels(evidence, 'editor-reference', 'editor-optimized');
    const child = await realpath(source);
    assert.equal(relative(evidence, child), 'source');
    await rename(child, join(evidence, 'source-unavailable'));
    const exported = join(optimized.installation, 'assets');
    for (const asset of fixture.catalog) {
        assert.equal(hash(await readFile(join(exported, asset.path))), asset.fingerprint);
    }
    assert.deepEqual(JSON.parse(await readFile(join(optimized.installation, 'project.json'), 'utf8')).visibility,
        fixture.visibility);
    const playerBaseline = await playerCapture(evidence, optimized.installation, false);
    const playerOptimized = await playerCapture(evidence, optimized.installation, true);
    assert.equal(playerBaseline.stats.occluded, 0);
    assert.equal(playerBaseline.stats.lod, 0);
    assert.equal(playerOptimized.stats.occluded, expectedHiddenLanterns);
    assert.equal(playerOptimized.stats.lod, 1);
    // Each directional map batches its own caster list. LOD separation can
    // change the combined draw count while keeping the shadow pixels identical.
    assert.ok(playerBaseline.stats.directional_shadow_draws > 0);
    assert.ok(playerOptimized.stats.directional_shadow_draws > 0);
    assert.ok(playerOptimized.stats.triangles < playerBaseline.stats.triangles);
    assertPixelsMatch(playerBaseline.pixels, playerOptimized.pixels);
    assertPixelsMatch(optimized.pixels, playerOptimized.pixels);
    const playerDifferences = await compareFramePixels(evidence, 'player-reference', 'player-optimized');
    await writeFile(join(evidence, 'mesh-visibility-report.json'), JSON.stringify({
        baseline, optimized, playerBaseline, playerOptimized, editorDifferences, playerDifferences,
    }, null, 2));
    console.log('Native mesh visibility evidence: ' + evidence);
});

test('Bulk LOD chains apply in one Undo and export with their catalog dependencies', {
    skip: process.platform === 'win32' && packageDirectory && root ? false : 'Requires the Windows Editor package and disposable output root',
    timeout: 75_000,
}, async () => {
    let evidence, installation, saved;
    await withEditor('bulk-lod-chains', async ({view, root: caseRoot}) => {
        evidence = caseRoot;
        const fixture = await writeMeshVisibilityFixture(join(evidence, 'source'));
        const first = fixture.visibility.mesh_lods[0];
        const original = fixture.catalog.find(asset => asset.id === first.base.model);
        const secondMesh = {model: '22f737f3-57b9-4a6d-b037-4e41a99b5ba9', mesh: '4c57b3e0-404b-4889-a934-5269b7051262'};
        const second = {...original, id: secondMesh.model, path: 'models/second.glb',
            meshes: original.meshes.map(mesh => ({...mesh, identity: {...mesh.identity, id: secondMesh.mesh}}))};
        await writeFile(join(fixture.assets, second.path), await readFile(join(fixture.assets, original.path)));
        await writeFile(join(fixture.assets, 'asset-catalog.json'),
            JSON.stringify({schema_version: 1, assets: [...fixture.catalog, second]}));
        const batch = {mesh_lods: [
            {base: first.base, variants: [{source: first.variants[0].source, below_height_px: 240}]},
            {base: secondMesh, variants: [{source: first.variants[0].source, below_height_px: 160}]},
        ]};
        const expected = {...batch, occluders: fixture.visibility.occluders};
        await view.invoke('editor_open_project',
            {manifestPath: fixture.manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.body.innerText.includes("Mesh Visibility Qualification")', 'bulk LOD fixture');
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        const panel = 'dialog[open] editor-mesh-visibility';
        await view.click(`${panel} summary`, {label: 'Project Mesh Visibility'});
        await view.click(`${panel} summary`, {label: 'Import LOD Chains'});
        const input = `${panel} .lod-import textarea`;
        await view.fill(input, JSON.stringify({mesh_lods: [batch.mesh_lods[0], batch.mesh_lods[0]]}));
        await view.waitFor(`document.querySelector('${panel} .lod-import [role="alert"]')?.textContent
            .includes('base mesh can only appear once')`, 'duplicate base rejected');
        await view.fill(input, JSON.stringify(batch));
        await view.waitFor(`document.querySelector('${panel} .lod-import [role="status"]')?.textContent.includes('2 LOD chains ready')`, 'valid batch reviewed');
        const before = await view.invoke('editor_snapshot');
        assert.deepEqual(before.project.visibility, fixture.visibility);
        await view.click(`${panel} button`, {label: 'Apply LOD Chains'});
        const applied = await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.mesh_lods?.length === 2 && s)', 'both chains applied');
        assert.deepEqual(applied.project.visibility, expected);
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.click('workspace-toolbar button', {label: 'Undo'});
        const undone = await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.mesh_lods?.length === 1 && s)', 'both chains reverted');
        assert.deepEqual(undone.project.visibility, fixture.visibility);
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.mesh_lods?.length === 2)', 'both chains restored');
        await view.click('workspace-toolbar button', {label: 'Save All'});
        const persisted = await view.waitFor(invoke + '("editor_snapshot").then(s => !s.dirty && !s.transaction && s)', 'batch saved');
        saved = JSON.parse(await readFile(fixture.manifest, 'utf8')).visibility;
        assert.deepEqual(saved, expected);
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: persisted.revision, destination});
        installation = (await view.invoke('editor_finish_project_build', {buildId: build.build_id})).path;
        const exported = JSON.parse(await readFile(join(installation, 'project.json'), 'utf8'));
        assert.deepEqual(exported.visibility, expected);
        assert.equal(hash(await readFile(join(installation, 'assets', second.path))), second.fingerprint);
    }, {openSample: false});
    await rename(join(evidence, 'source'), join(evidence, 'source-unavailable'));
    const player = join(installation, 'game.exe');
    const locations = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(evidence, 'player-profile', key.toLowerCase())]));
    await Promise.all(Object.values(locations).map(path => mkdir(path, {recursive: true})));
    const {stdout} = await execute(player, ['--smoke-test'], {
        cwd: evidence, env: {...process.env, ...locations}, windowsHide: true, timeout: 30_000,
    });
    assert.match(stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    await writeFile(join(evidence, 'bulk-lod-report.json'), JSON.stringify({saved, player: stdout.trim()}, null, 2) + '\n');
});

async function authorVisibility(fixture) {
    const inspector = 'dialog[open] editor-mesh-visibility';
    await withEditor('mesh-visibility-authoring', async ({view}) => {
        await view.invoke('editor_open_project',
            {manifestPath: fixture.manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.body.innerText.includes("Mesh Visibility Qualification")', 'the new visibility project');
        await view.click('button[popovertarget="editor-game-menu"]');
        await view.click('#editor-game-menu button', {label: 'Scene Information…'});
        await view.click(inspector + ' summary', {label: 'Project Mesh Visibility'});
        const pick = async (picker, label) => {
            await view.click(`${inspector} ${picker} input`);
            await view.click(`${inspector} ${picker} [role="option"] span`, {label});
        };
        await pick('editor-search-picker:first-of-type', 'wall / wall');
        await view.click(inspector + ' input[type="checkbox"]');
        await view.click(inspector + ' button', {label: 'Apply Mesh Visibility'});
        await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.occluders?.length === 1)', 'authored wall occlusion');
        await pick('fieldset > editor-search-picker:first-of-type', 'lantern / lantern');
        await view.click(inspector + ' button', {label: 'Add LOD Level'});
        await pick('.lod-level editor-search-picker', 'low / low');
        await view.fill(inspector + ' input[inputmode="decimal"]', '230');
        await view.click(inspector + ' button', {label: 'Apply Mesh Visibility'});
        const applied = await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.mesh_lods?.length === 1 && s)',
            'authored mesh LOD');
        assert.deepEqual(applied.project.visibility, fixture.visibility);
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
        await view.waitFor('!document.querySelector("dialog[open]")', 'Scene Information closed');
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(invoke + '("editor_snapshot").then(s => !s.project.visibility?.mesh_lods?.length && ' +
            's.project.visibility?.occluders?.length === 1)', 'LOD Undo preserves the earlier wall tag');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(invoke + '("editor_snapshot").then(s => s.project.visibility?.mesh_lods?.length === 1)', 'LOD restored by Redo');
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")', 'Save All acknowledgment');
        assert.deepEqual(JSON.parse(await readFile(fixture.manifest, 'utf8')).visibility, fixture.visibility);
    }, {openSample: false});
}

async function editorCapture(evidence, fixture, enabled, destination) {
    const label = enabled ? 'editor-optimized' : 'editor-reference';
    const directory = join(evidence, label);
    await mkdir(directory);
    let result;
    await withEditor(label, async ({view}) => {
        await view.invoke('editor_open_project',
            {manifestPath: fixture.manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor('document.body.innerText.includes("Mesh Visibility Qualification")', 'mesh visibility fixture');
        await view.resize(1580, 920);
        const after = (await frameIndices(directory)).at(-1) ?? -1;
        await view.click('workspace-toolbar button', {label: 'Play'});
        await view.waitFor(invoke + '("editor_viewport_editor_state").then(s => s.settings.view === "game")', 'Game view');
        const expected = enabled ? optimizedTriangles : referenceTriangles;
        const status = await view.waitFor(invoke + '("editor_viewport_status").then(s => s.visible && !s.error && ' +
            '!s.visibility_diagnostic && s.render_visibility?.triangles === ' + expected + ' && s)',
        'camera visibility stats with expected triangle count');
        const pixels = await capture(directory, after, join(evidence, label + '.ppm'));
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const snapshot = await view.waitFor(invoke + '("editor_snapshot").then(s => s.mode === "edit" && s)', 'Stop Play');
        let installation;
        if (destination) {
            const staged = await view.invoke('editor_prepare_project_build', {expectedRevision: snapshot.revision, destination});
            installation = (await view.invoke('editor_finish_project_build', {buildId: staged.build_id})).path;
        }
        result = {stats: status.render_visibility, pixels, installation};
    }, {openSample: false, environment: runEnvironment(directory, enabled)});
    return result;
}

async function playerCapture(evidence, installation, enabled) {
    const label = enabled ? 'player-optimized' : 'player-reference';
    const directory = join(evidence, label);
    const frames = join(directory, 'frames');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(directory, key.toLowerCase())]));
    await Promise.all([frames, ...Object.values(paths)].map(path => mkdir(path, {recursive: true})));
    const executable = join(installation, 'game.exe');
    assert.equal(hash(await readFile(executable)), hash(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const child = spawn(executable, [], {cwd: directory, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...paths, ...runEnvironment(frames, enabled)}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error: String(error)}));
        child.once('exit', code => resolve({code}));
    });
    try {
        const pixels = await capture(frames, -1, join(evidence, label + '.ppm'));
        const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', nativePointer, String(child.pid), executable, 'player-route-close'], {timeout: 6500, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
        assert.deepEqual(await Promise.race([exited, delay(24_000, {timeout: true}, {ref: false})]), {code: 0});
        return {pixels, stats: await playerVisibilityStats(paths.ENGINE_LOG_DIR, child.pid)};
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
    }
}

async function playerVisibilityStats(logs, pid) {
    const session = (await readdir(logs)).find(name => name.startsWith('game-' + pid + '-'));
    assert.ok(session);
    const lines = await readFile(join(logs, session, '000000.jsonl'), 'utf8');
    const entry = lines.trim().split('\n').map(line => JSON.parse(line))
        .find(row => row.component === 'game_visibility' && row.message.startsWith('full_detail='));
    assert.ok(entry, 'Player logged the presented visibility counts');
    return Object.fromEntries([...entry.message.matchAll(/(\w+)=(\d+)/g)].map(match => [match[1], Number(match[2])]));
}

function runEnvironment(directory, enabled) {
    const toggle = enabled ? '1' : '0';
    return {VK_LAYER_PATH: layer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: directory, VK_SCREENSHOT_FRAMES: '0-140',
        ENGINE_OCCLUSION: toggle, ENGINE_MESH_LODS: toggle, ENGINE_LOG_MODE: 'debug'};
}

async function frameIndices(directory) {
    return (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name))
        .map(name => Number.parseInt(name, 10)).sort((a, b) => a - b);
}

async function capture(directory, after, evidence) {
    const deadline = Date.now() + 12_000;
    while (Date.now() < deadline) {
        for (const index of (await frameIndices(directory)).filter(index => index > after).reverse()) {
            const file = await readFile(join(directory, index + '.ppm'));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(file.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]), height = Number(header[2]);
            if (width < 320 || height < 240 || file.length !== header[0].length + width * height * 3) continue;
            const data = file.subarray(header[0].length);
            const contentWidth = Math.min(width, height * 3);
            const hud = sample(data, width, height,
                (width - contentWidth) * .5 + contentWidth * visibleHudAnchor[0], height * visibleHudAnchor[1]);
            if (!(hud[1] > hud[0] + 65 && hud[1] > hud[2] + 40)) continue;
            const world = ([x, y]) => sample(data, width, height, width * .5 + x * height / 8, height * .5 - y * height / 8);
            const lantern = world(visibleLanternPosition);
            assert.ok(lantern[2] > lantern[0] + 35, 'The exposed lantern renders in both comparison arms');
            const wall = world([0, -.75]);
            await writeFile(evidence, file);
            return {index, width, height, hud, lantern, wall};
        }
        await delay(35);
    }
    throw new Error('No Game frame with the authored comparison HUD in ' + directory);
}

function sample(data, width, height, x, y) {
    const col = Math.round(x), row = Math.round(y);
    assert.ok(col >= 3 && col < width - 3 && row >= 3 && row < height - 3);
    const sum = [0, 0, 0];
    for (let dy = -3; dy <= 3; dy++) {
        for (let dx = -3; dx <= 3; dx++) {
            const offset = ((row + dy) * width + col + dx) * 3;
            for (let channel = 0; channel < 3; channel++) sum[channel] += data[offset + channel];
        }
    }
    return sum.map(value => value / 49);
}

function assertPixelsMatch(reference, measured) {
    for (const key of ['hud', 'lantern', 'wall']) {
        assert.ok(reference[key].every((value, index) => Math.abs(value - measured[key][index]) <= 3),
            'Measured ' + key + ' pixels match the fixed authored fixture');
    }
}

async function compareFramePixels(evidence, referenceName, measuredName) {
    const files = await Promise.all([referenceName, measuredName].map(name => readFile(join(evidence, name + '.ppm'))));
    const captures = files.map(file => {
        const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(file.toString('ascii', 0, 120));
        assert.ok(header);
        return {width: Number(header[1]), height: Number(header[2]), data: file.subarray(header[0].length)};
    });
    const [reference, measured] = captures;
    assert.deepEqual([reference.width, reference.height], [measured.width, measured.height]);
    let different = 0;
    for (let offset = 0; offset < reference.data.length; offset += 3) {
        if ([0, 1, 2].some(channel => Math.abs(reference.data[offset + channel] - measured.data[offset + channel]) > 3)) {
            different++;
        }
    }
    const total = reference.width * reference.height;
    assert.ok(different / total < .0005, 'The complete framebuffer agrees within subpixel raster tolerance');
    return {different, total};
}

function hash(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}
