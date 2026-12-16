import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const panel = 'editor-biome-tools';
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const world = 'biome-world';
const west = 'cell-west';
const east = 'cell-east';
const mask = {min_xz: [-5.5, -1.5], max_xz: [-3.5, 1.5]};
const modelPath = 'models/plant.glb';
const terrainId = 'b2f51247-6321-49c2-adc1-a6438504a400';
const upright = {rotation: [0, 0, 0], scale: [1, 1, 1]};
const camera = {position: [0, 16, 10], yaw: 0, pitch: -1.04, vertical_fov: .8, near: .1, far: 100};
const playerStart = [-4.5, .95, -3.3];

async function writeFixture(root, {
    name = 'Biome Qualification', start = playerStart, heightAt, layers = [], extraAssets = [], worldEntities = [],
    manualPlantPosition = [-4.75, 0, -2.75],
} = {}) {
    const assets = join(root, 'assets');
    const directories = [...new Set(['scenes', 'models', ...[...layers, ...extraAssets].map(asset => asset.path.split('/')[0])])];
    await Promise.all(directories.map(directory => mkdir(join(assets, directory), {recursive: true})));
    const records = [];
    await Promise.all([...layers, ...extraAssets].map(asset => writeFile(join(assets, asset.path), asset.bytes)));
    for (const asset of [...layers, ...extraAssets].filter(asset => asset.id)) {
        records.push({id: asset.id, path: asset.path, revision: 1, kind: 'texture', bytes: asset.bytes.length,
            fingerprint: createHash('sha256').update(asset.bytes).digest('hex')});
    }
    const tiles = [];
    for (let x = 0; x < 2; x++) {
        const id = `b2f51247-6321-49c2-adc1-a6438504a40${x + 1}`;
        const path = `terrain-${id}.terrain-tile`;
        const bytes = terrainBytes(x, layers, heightAt);
        await writeFile(join(assets, path), bytes);
        records.push({id, path, revision: 1, kind: 'terrain_tile', bytes: bytes.length,
            fingerprint: createHash('sha256').update(bytes).digest('hex'),
            ...(layers.length ? {dependencies: layers.map(layer => layer.id)} : {})});
        tiles.push(entity(`ground-${x}`, [x * 6 - 6, 0, -4], [component('tile', {kind: 'terrain_tile',
            settings: {asset_id: id, max_walkable_slope_degrees: 45, interaction: {}}})]));
    }
    const hand = entity('manual-tree', manualPlantPosition, [component('mesh', {kind: 'mesh_renderer', model_path: modelPath, mesh_index: 0})]);
    hand.foliage_instance = {seed: 1};
    const observer = entity('local-player', start, [
        component('body', {kind: 'collider', collider: {kind: 'box', half_extents: [.2, .9, .2], offset: [0, 0, 0]}}),
        component('motor', {kind: 'character_controller', settings: {walk_speed: 2, ground_acceleration: 30,
            air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .02, step_height: .15,
            coyote_ticks: 5, jump_buffer_ticks: 5, jump_action: 'jump'}}),
        component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}}),
    ]);
    const documents = {[world]: [...tiles, observer, ...worldEntities], [west]: [hand], [east]: [entity('east-marker', [3, 0, 0], [])]};
    await Promise.all(Object.entries(documents).map(([id, entities]) => writeFile(join(assets, 'scenes', `${id}.json`),
        JSON.stringify({schema_version: 1, camera, entities, bindings: {}, lights: [], environment: {ambient_linear: [1, 1, 1], sky_exposure_ev: 0}}))));
    const manifest = join(root, 'project.json');
    await Promise.all([
        writeFile(join(assets, modelPath), await redPlant()),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: records})),
        writeFile(manifest, JSON.stringify({schema_version: 1, name, fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: world, behaviors: [], scenes: Object.keys(documents).map(id => ({id, asset_path: `scenes/${id}.json`})),
            input_profile: {schema_version: 1, movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
                actions: [{id: 'jump', key: 'space'}]},
            world_regions: [west, east].map((id, index) => ({world, scene: id, bounds: {
                min: [-6 + 6 * index, -1, -4], max: [6 * index, 5, 4],
            }, preload_distance: 2, release_distance: 4}))})),
    ]);
    return manifest;
}

// A solid color makes the ordinary palette model distinguishable from the engine's green canopy.
async function redPlant() {
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const endJson = 20 + cube.readUInt32LE(12);
    const source = JSON.parse(cube.toString('utf8', 20, endJson));
    source.materials[0].pbrMetallicRoughness.baseColorFactor = [.72, .026, .018, 1];
    const json = Buffer.from(JSON.stringify(source));
    const aligned = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 0x20)]);
    const header = Buffer.from(cube.subarray(0, 20));
    header.writeUInt32LE(header.length + aligned.length + cube.length - endJson, 8);
    header.writeUInt32LE(aligned.length, 12);
    return Buffer.concat([header, aligned, cube.subarray(endJson)]);
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function entity(key, position, components, scale = upright.scale) {
    return {key, name: key, active: true, transform: {position, rotation: upright.rotation, scale}, components};
}

function terrainBytes(gridX, layers, heightAt = (_x, z) => z <= 5 ? 0 : (z - 5) * 1.5) {
    const columns = 7, rows = 9, samples = columns * rows, cells = (columns - 1) * (rows - 1);
    const sampleStart = 67 + layers.length * 36;
    const bytes = Buffer.alloc(sampleStart + samples * 8 + cells);
    bytes.write('GETT', 0, 'ascii');
    bytes.writeUInt16LE(1, 4);
    bytes.write(terrainId, 6, 'ascii');
    bytes.writeInt32LE(gridX, 42);
    bytes.writeUInt32LE(columns, 50);
    bytes.writeUInt32LE(rows, 54);
    bytes.writeFloatLE(1, 58);
    bytes.writeFloatLE(1, 62);
    bytes.writeUInt8(layers.length, 66);
    layers.forEach((layer, index) => bytes.write(layer.id, 67 + index * 36, 'ascii'));
    for (let z = 0; z < rows; z++) for (let x = 0; x < columns; x++) {
        const index = z * columns + x;
        bytes.writeFloatLE(heightAt(gridX * (columns - 1) + x, z), sampleStart + index * 4);
        bytes[sampleStart + samples * 4 + cells + index * 4] = 255;
    }
    return bytes;
}

async function openProject(view, manifestPath, name = 'Biome Qualification') {
    await view.invoke('editor_open_project', {manifestPath, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector("editor-workspace") && document.body.innerText.includes(${JSON.stringify(name)})`,
        'native biome workspace');
    await view.resize(1420, 840);
}

async function openBiomes(view) {
    if (!await view.evaluate(`!!document.querySelector('${panel}')`)) {
        await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
    }
    if (!await view.evaluate(`!!document.querySelector('${panel} section')`)) await view.click(panel + ' button', {label: 'Biomes'});
    await view.waitFor(`!!document.querySelector('${panel} section')`, 'Biome tools');
}

async function openScene(view, id) {
    await save(view);
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    const picker = 'dialog[open] editor-search-picker.scene-picker';
    const search = picker + ' input[role="combobox"]';
    await view.fill(search, `scenes/${id}.json`);
    const option = picker + ' [aria-label="Scene results"] [role="option"][aria-selected="true"] > span';
    await view.waitFor(`document.querySelector(${JSON.stringify(option)})?.textContent === ${JSON.stringify(`scenes/${id}.json`)}`,
        `registered scene ${id}`);
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    await view.waitFor(snapshot + `.then(s => s.active_scene_id === ${JSON.stringify(id)})`, `the opened scene ${id}`);
    if (await view.evaluate(`!!document.querySelector(${JSON.stringify(search)})`)) {
        await view.click('dialog[open] button', {label: 'Close Scene Information'});
    }
    await view.waitFor('!document.querySelector("dialog[open]")', 'Scene Information closed');
    await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
}

function field(label, tag, scope = panel) {
    return `Array.from(document.querySelectorAll('${scope} ${tag}')).find(control => control.getAttribute("aria-label") === ${JSON.stringify(label)} || ` +
        `control.closest("label")?.firstChild?.textContent?.trim() === ${JSON.stringify(label)})`;
}

async function choose(view, label, value, scope = panel) {
    const control = field(label, 'select', scope);
    await view.waitFor(`(() => {const c = ${control}; return !!c && !c.matches(':disabled') && ` +
        `Array.from(c.options).some(option => option.value === ${JSON.stringify(value)} && !option.disabled);})()`, label);
    await view.evaluate(`(() => {const c = ${control}; c.value = ${JSON.stringify(value)}; ` +
        'c.dispatchEvent(new Event("input", {bubbles:true})); c.dispatchEvent(new Event("change", {bubbles:true}));})()');
    await view.waitFor(`(${control})?.value === ${JSON.stringify(value)}`, `${label} selection`);
}

async function setField(view, label, value, scope = panel) {
    const control = field(label, 'input', scope);
    await view.waitFor(`(() => {const c = ${control}; return !!c && !c.matches(':disabled');})()`, label);
    await view.evaluate(`(() => {const c = ${control}; c.dataset.qualificationField = ${JSON.stringify(label)}; ` +
        'c.scrollIntoView({block:"center", inline:"nearest"});})()');
    await view.fill(`${scope} input[data-qualification-field=${JSON.stringify(label)}]`, String(value));
}

async function toggle(view, label, value = true) {
    const control = `Array.from(document.querySelectorAll('${panel} input[type="checkbox"]')).find(control => ` +
        `control.closest('label')?.textContent.trim() === ${JSON.stringify(label)})`;
    await view.waitFor(`(() => {const c = ${control}; return !!c && !c.matches(':disabled');})()`, label);
    if (await view.evaluate(`(${control}).checked`) === value) return;
    await view.evaluate(`(${control}).dataset.biomeTestField = ${JSON.stringify(label)}`);
    await view.click(`${panel} input[data-biome-test-field=${JSON.stringify(label)}]`);
    await view.waitFor(`(${control})?.checked === ${value}`, `${label} checkbox`);
}

function toggleCell(view, label, value = true) {
    return toggle(view, label, value);
}

async function deriveDrainage(view, root) {
    const water = 'editor-water-tools';
    await view.click(water + ' button', {label: 'Water and Watershed'});
    await choose(view, 'Workflow', 'watershed', water);
    await view.click(water + ' button', {label: 'Preview Watershed'});
    await view.waitFor(`document.querySelector('${water} [role="status"]')?.textContent.includes('13 × 9 samples')`,
        'drainage of the two terrain tiles');
    await view.click(water + ' button', {label: 'Commit Watershed'});
    await view.waitFor(`!Array.from(document.querySelectorAll('${water} button')).some(button => ` +
        `button.textContent.trim() === 'Commit Watershed')`, 'published derived drainage');
    const entry = (await catalog(root)).find(asset => asset.kind === 'terrain_drainage');
    assert.equal(entry?.dependencies.length, 2);
    await view.click(water + ' button', {label: 'Water and Watershed'});
    return entry;
}

async function saveRule(view, root, {seed, density, minMoisture, minElevation}) {
    await setField(view, 'Seed', seed);
    await setField(view, 'Density per m²', density);
    await setField(view, 'Minimum spacing (m)', .65);
    if (minElevation !== undefined) await setField(view, 'Minimum elevation', minElevation);
    await setField(view, 'Maximum elevation', .4);
    await setField(view, 'Maximum slope', 27);
    if (minMoisture !== undefined) {
        await toggle(view, 'Filter by moisture');
        await setField(view, 'Minimum moisture', minMoisture);
    }
    const model = (await catalog(root)).find(entry => entry.path === modelPath);
    assert.ok(model?.meshes[0]?.identity?.id);
    await view.click(panel + ' button', {label: 'Add Palette Mesh'});
    await choose(view, 'Palette mesh 1', `${model.id}/${model.meshes[0].identity.id}`);
    const prior = new Set((await catalog(root)).filter(asset => asset.kind === 'biome_rule').map(asset => asset.id));
    await view.click(panel + ' button', {label: 'Save Rule Revision'});
    await view.waitFor(`document.querySelector('${panel} [role="status"]')?.textContent.includes('Saved biome rule revision')`,
        'the saved biome rule revision');
    const published = (await catalog(root)).filter(asset => asset.kind === 'biome_rule' && !prior.has(asset.id));
    assert.equal(published.length, 1);
    const [entry] = published;
    const revision = entry.id;
    assert.deepEqual(entry.dependencies, [model.id]);
    const bytes = await readFile(join(root, entry.path));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), entry.fingerprint);
    const rule = JSON.parse(bytes.toString('utf8'));
    assert.notEqual(rule.rule_id, revision);
    assert.equal(rule.seed, seed);
    assert.equal(rule.palette[0].model, model.id);
    assert.equal(rule.palette[0].mesh, model.meshes[0].identity.id);
    assert.equal(rule.moisture?.[0], minMoisture);
    return {revision, stable: rule.rule_id, palette: rule.palette[0], seed};
}

async function regenerate(view, cells) {
    const before = await view.invoke('editor_snapshot');
    await view.click(panel + ' button', {label: 'Preview Regeneration'});
    await view.waitFor(`document.querySelector('${panel} [role="status"]')?.textContent.includes('across ${cells.length} areas')`,
        'the requested preview areas');
    assert.equal((await view.invoke('editor_snapshot')).revision, before.revision);
    await view.click(panel + ' button', {label: 'Commit Regeneration'});
    await view.waitFor(snapshot + `.then(s => s.revision > ${before.revision})`, 'the committed biome edit');
}

function generated(entities, rule) {
    return entities.filter(entity => entity.biome_provenance?.rule_id === rule.stable);
}

function verifyGenerated(documents, rule, targets) {
    const used = new Set();
    const positions = [];
    for (const cell of targets) {
        const plants = generated(documents[cell], rule);
        assert.ok(plants.length > 0);
        for (const plant of plants) {
            assert.ok(!used.has(plant.key));
            used.add(plant.key);
            const [x, y, z] = plant.transform.position;
            assert.ok(cell === west ? x >= -6 && x < 0 : x >= 0 && x < 6);
            assert.ok(y <= .4001 && z < 1.3, 'High and steep parts of the terrain do not receive plants');
            assert.ok(!(x >= mask.min_xz[0] && x < mask.max_xz[0] && z >= mask.min_xz[1] && z < mask.max_xz[1]));
            assert.ok(positions.every(([otherX, otherZ]) => Math.hypot(x - otherX, z - otherZ) >= .6499),
                'Minimum spacing remains valid across the cell boundary');
            positions.push([x, z]);
            const mesh = plant.components.find(component => component.data.kind === 'mesh_renderer');
            assert.equal(mesh.data.asset_id, rule.palette.model);
            assert.equal(mesh.data.mesh_id, rule.palette.mesh);
        }
    }
}

async function catalog(root) {
    return JSON.parse(await readFile(join(root, 'asset-catalog.json'), 'utf8')).assets;
}

async function readScene(root, id) {
    return JSON.parse(await readFile(join(root, 'scenes', `${id}.json`), 'utf8'));
}

async function readCells(root) {
    return {[west]: (await readScene(root, west)).entities, [east]: (await readScene(root, east)).entities};
}

async function save(view) {
    const current = await view.invoke('editor_snapshot');
    if (!current.dirty && !current.project_dirty && current.scenes.every(scene => !scene.dirty)) return;
    await view.click('workspace-toolbar button', {label: 'Save All'});
    await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty))',
        'all biome scenes and assignments saved');
    await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")',
        'Save All acknowledged the committed revision');
    assert.deepEqual(await view.evaluate('[...document.querySelectorAll("#workspace-save-results li p")].map(el => el.textContent.trim())'), []);
}

async function rebuildCanopy(view, cell) {
    await view.click('workspace-tabs [role="tab"]', {label: 'World'});
    await view.click(`editor-world-map .list-cell[data-cell=${JSON.stringify(cell)}]`);
    if (!await view.evaluate('!!document.querySelector("editor-world-canopy")?.getClientRects().length')) {
        await view.click('editor-world-map button', {label: 'Distant Canopy'});
    }
    await view.click('editor-world-canopy button', {label: 'Rebuild Distant Canopy'});
    await view.waitFor('document.querySelector("editor-world-canopy .status")?.textContent.includes("Up to date")',
        `current canopy for ${cell}`);
    await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
}

async function canopyStates(view) {
    const {workspace_generation, revision} = await view.invoke('editor_authoring_scope');
    const result = await view.invoke('editor_world_canopy_status', {worldId: world, expectedGeneration: workspace_generation, expectedRevision: revision});
    return Object.fromEntries(result.map(entry => [entry.scene_id, entry.state]));
}


export {camera, catalog, canopyStates, choose, component, deriveDrainage, east, entity, field, generated, mask, modelPath, openBiomes,
    openProject, openScene, panel, readCells, readScene, rebuildCanopy, regenerate, save, saveRule, setField, snapshot, toggle,
    toggleCell, verifyGenerated, west, world, writeFixture};
