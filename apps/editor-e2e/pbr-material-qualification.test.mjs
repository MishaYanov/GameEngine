import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {deflateSync} from 'node:zlib';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const execute = promisify(execFile);
const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const viewportState = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const camera = {position: [0, 3, 12], yaw: 0, pitch: 0, vertical_fov: .85, near: .1, far: 85};
const sceneId = 'material-grid';
const maskPath = 'textures/weathering-ramp.png';
const emissionPath = 'models/emissive.glb';
const assetTools = 'editor-asset-authoring';
const pbrFields = 'editor-pbr-material-fields';
const pbrSwatches = {
    'weather-a': [-4.1, 5.25, 1.5], 'weather-b': [4.1, 5.25, 1.5],
    emission: [-2.25, 5.25, 1.5], 'emission-twin': [0, 3.75, 1.5], cutout: [2.25, 5.25, 1.5],
    dielectric: [-.82, 5.25, 1.5], metal: [.82, 5.25, 1.5],
    'filtered-far': [-9.2, 1.2, -31], 'legacy-far': [9.2, 1.2, -31],
    'filtered-near': [-.83, 1.93, 9], 'legacy-near': [.83, 1.93, 9],
};

test('Native material Inspector, masked PBR, and filtered texture detail match the exported Player', {
    skip: configured ? false : 'Set the packaged Editor, output path and Vulkan screenshot layer on Windows',
    timeout: 240_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'pbr-material-'));
    const source = join(evidence, 'source');
    const {manifest, files} = await writeFixture(source);
    const maskSource = join(evidence, 'weathering-ramp.png');
    const maskBytes = rgbaPng(32, 8, x => [Math.round(255 * x / 31), 251, 15, 255]);
    await writeFile(maskSource, maskBytes);
    const replacement = join(evidence, 'emissive-replacement.glb');
    const replacementBytes = emissivePlate(true);
    await writeFile(replacement, replacementBytes);
    let maskId;
    await withEditor('pbr-authoring', async ({view, pid}) => {
        await openProject(view, manifest);
        maskId = await importMask(view, pid, source, maskSource);
        for (const key of ['weather-a', 'weather-b']) await addWeathering(view, key, maskId);
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + `.then(s => {${statePredicate('weather-b', false)}})`, 'Undo removes the second weathering edit');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(snapshot + `.then(s => {${statePredicate('weather-b', true, maskId)}})`, 'Redo restores the shared mask');
        await view.click('workspace-toolbar button', {label: 'Save All'});
        await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s.scenes.every(scene => !scene.dirty))',
            'saved PBR material settings');
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")',
            'the Save All acknowledgment');
    }, {openSample: false});

    let installed, editorBefore, editor, reimported;
    const editorFrames = join(evidence, 'editor-frames');
    await mkdir(editorFrames);
    await withEditor('pbr-reopen-render', async ({view, pid}) => {
        await openProject(view, manifest);
        const saved = await view.invoke('editor_snapshot');
        for (const key of ['weather-a', 'weather-b']) assert.deepEqual(materialOf(saved, key), weathering(maskId));
        assert.equal(materialOf(saved, 'legacy-far'), undefined);
        await view.waitFor(viewport + '.then(s => s.visible && !s.error && s.draw_calls >= 8)', 'native Scene material grid');
        const scene = await capture(editorFrames, -1);
        await writeFile(join(evidence, 'editor-scene-pbr.ppm'), scene.bytes);
        editorBefore = await measure(editorFrames, evidence, 'editor-play-original', scene.index, await play(view), false);
        await view.click('workspace-toolbar button', {label: 'Stop'});
        await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Editor Play stopped');
        await view.waitFor(viewportState + '.then(s => s.settings.view === "scene")', 'native Editor Scene surface');
        reimported = await reimportEmission(view, pid, source, replacement);
        const afterImport = await capture(editorFrames, editorBefore.index);
        editor = await measure(editorFrames, evidence, 'editor-play-reimported', afterImport.index, await play(view), true);
        for (const key of ['emissionLeft', 'emissionTwinLeft']) {
            assert.ok(editor.samples[key].mean[2] > editorBefore.samples[key].mean[2] + 40, `Reimport publishes new pixels for ${key}`);
        }
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'second Editor Play stopped');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false, environment: captureEnvironment(editorFrames)});

    const packaged = join(installed.path, 'assets');
    const expectedFiles = new Map(files);
    expectedFiles.set(emissionPath, hash(replacementBytes));
    expectedFiles.set(maskPath, hash(maskBytes));
    for (const [path, expected] of expectedFiles) {
        assert.equal(hash(await readFile(join(packaged, path))), expected, `frozen asset ${path}`);
    }
    const entries = JSON.parse(await readFile(join(packaged, 'asset-catalog.json'), 'utf8')).assets;
    assert.equal(entries.filter(entry => entry.id === maskId && entry.kind === 'texture').length, 1);
    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));
    const player = await installedPlayer(installed.path, evidence);
    for (const probe of ['emissionLeft', 'emissionRight', 'emissionTwinLeft', 'emissionTwinRight',
        'weatherABase', 'weatherACoat', 'cutoutSolid', 'cutoutHole', 'cutoutShadow']) {
        const difference = editor.samples[probe].mean.map((value, channel) => Math.abs(value - player.samples[probe].mean[channel]));
        assert.ok(difference.every(value => value < 13), `Editor and Player colors agree for ${probe}: ${difference}`);
    }
    await writeFile(join(evidence, 'pbr-authoring-report.json'), JSON.stringify({editorBefore, editor, player, maskId,
        reimported, exportPath: installed.path}, null, 2) + '\n');
    console.log('PBR material qualification evidence: ' + evidence);
});

async function writeFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'textures', 'models'].map(path => mkdir(join(assets, path), {recursive: true})));
    const gray = [.22, .22, .22, 1];
    const checkerboard = rgbaPng(129, 129, (x, y) => {
        const gray = (Math.floor(x / 8) + Math.floor(y / 8)) % 2 ? 236 : 18;
        return [gray, gray, gray, 255];
    });
    const patterned = {pbrMetallicRoughness: {baseColorTexture: {index: 0}, metallicFactor: 0, roughnessFactor: 1}};
    const files = new Map([
        ['models/plate.glb', plate({pbrMetallicRoughness: {baseColorFactor: gray, metallicFactor: 0, roughnessFactor: .62}})],
        [emissionPath, emissivePlate(false)],
        ['models/cutout.glb', plate({alphaMode: 'MASK', alphaCutoff: .5,
            pbrMetallicRoughness: {baseColorTexture: {index: 0}, metallicFactor: 0, roughnessFactor: .85}},
            rgbaPng(16, 8, x => [230, 22, 175, x < 8 ? 255 : 0]))],
        ['models/pattern.glb', plate(patterned, checkerboard, 16)],
        ['models/pattern-near.glb', plate(patterned, checkerboard, 2)],
    ]);
    await Promise.all([...files].map(([path, bytes]) => writeFile(join(assets, path), bytes)));
    const entities = [
        card('weather-a', 'plate', [1.53, 1.41, 1]), card('weather-b', 'plate', [1.53, 1.41, 1]),
        card('emission', 'emissive', [1.5, 1.41, 1], {}), card('emission-twin', 'emissive', [1.5, 1.41, 1], {}),
        card('cutout', 'cutout', [1.5, 1.41, 1], {}),
        card('cutout-behind', 'plate', [2.22, 1.96, 1], null, [2.72, 5.43, -.1], [.05, .65, .95, 1]),
        card('dielectric', 'plate', [1.24, 1.41, 1], {metallic: 0, roughness: .79}),
        card('metal', 'plate', [1.24, 1.41, 1], {metallic: 1, roughness: .4}),
        card('filtered-far', 'pattern', [9.4, 5.2, 1], {}), card('legacy-far', 'pattern', [9.4, 5.2, 1]),
        card('filtered-near', 'pattern-near', [1.3, .57, 1], {}), card('legacy-near', 'pattern-near', [1.3, .57, 1]),
    ];
    const assetPath = `scenes/${sceneId}.json`;
    const manifest = join(root, 'project.json');
    const sun = {key: 'sun', name: 'Angled test light', kind: 'directional', position: [0, 0, 0],
        direction: [.6, -.15, -1], color: [1, 1, 1], intensity: 1.8, range: 30};
    await Promise.all([
        writeFile(join(assets, assetPath), JSON.stringify({schema_version: 8, bindings: {}, camera,
            lights: [sun], environment: {ambient_linear: [.35, .35, .35], sky_exposure_ev: 0}, entities})),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: 'PBR Qualification', fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: sceneId, behaviors: [], scenes: [{id: sceneId, asset_path: assetPath}]})),
    ]);
    return {manifest, files: [...files].map(([path, bytes]) => [path, hash(bytes)])};
}

function emissivePlate(reimported) {
    const left = reimported ? [18, 28, 244, 255] : [244, 18, 18, 255];
    const right = reimported ? [244, 225, 18, 255] : [18, 244, 18, 255];
    return plate({pbrMetallicRoughness: {baseColorFactor: [.018, .018, .018, 1], metallicFactor: 0},
        emissiveFactor: [.74, .74, .74], emissiveTexture: {index: 0}}, rgbaPng(16, 8, x => x < 8 ? left : right));
}

function card(key, model, scale, pbr = null, position = pbrSwatches[key], tint = [1, 1, 1, 1]) {
    const data = {kind: 'mesh_renderer', model_path: `models/${model}.glb`, mesh_index: 0};
    if (pbr !== null || tint[0] !== 1) data.material = {base_color_factor: tint, ...(pbr === null ? {} : {pbr})};
    return {key, name: key, active: true, transform: {position, rotation: [0, 0, 0], scale},
        components: [{id: 'mesh', schema_version: 1, enabled: true, data}]};
}

// The test plates share ordinary model-local positions, normals and color UVs.
function plate(material, texture, repeats = 1) {
    const data = Buffer.alloc(4 * (3 + 3 + 2) * 4 + 12);
    const positions = [-.5, -.5, 0, .5, -.5, 0, .5, .5, 0, -.5, .5, 0];
    const normals = [0, 0, 1, 0, 0, 1, 0, 0, 1, 0, 0, 1];
    const uv = [0, repeats, repeats, repeats, repeats, 0, 0, 0];
    for (const [index, value] of [...positions, ...normals, ...uv].entries()) data.writeFloatLE(value, index * 4);
    for (const [index, value] of [0, 1, 2, 0, 2, 3].entries()) data.writeUInt16LE(value, 128 + index * 2);
    const document = {asset: {version: '2.0', generator: 'Game Engine native material fixture'}, scene: 0,
        scenes: [{nodes: [0]}], nodes: [{mesh: 0}], meshes: [{name: 'Authored plate', primitives: [
            {attributes: {POSITION: 0, NORMAL: 1, TEXCOORD_0: 2}, indices: 3, material: 0},
        ]}], bufferViews: [
            {buffer: 0, byteOffset: 0, byteLength: 48}, {buffer: 0, byteOffset: 48, byteLength: 48},
            {buffer: 0, byteOffset: 96, byteLength: 32}, {buffer: 0, byteOffset: 128, byteLength: 12},
        ], accessors: [
            {bufferView: 0, count: 4, type: 'VEC3', componentType: 5126, min: [-.5, -.5, 0], max: [.5, .5, 0]},
            {bufferView: 1, count: 4, type: 'VEC3', componentType: 5126},
            {bufferView: 2, count: 4, type: 'VEC2', componentType: 5126},
            {bufferView: 3, count: 6, type: 'SCALAR', componentType: 5123},
        ], materials: [{doubleSided: true, ...material}]};
    const binary = texture ? Buffer.concat([data, texture]) : data;
    if (texture) {
        document.bufferViews.push({buffer: 0, byteOffset: data.length, byteLength: texture.length});
        document.images = [{bufferView: 4, mimeType: 'image/png'}];
        document.textures = [{source: 0}];
    }
    document.buffers = [{byteLength: binary.length}];
    const json = glbChunk(Buffer.from(JSON.stringify(document)), 0x4e4f534a, 32);
    const bin = glbChunk(binary, 0x004e4942, 0);
    const header = Buffer.alloc(12);
    header.write('glTF');
    header.writeUInt32LE(2, 4);
    header.writeUInt32LE(header.length + json.length + bin.length, 8);
    return Buffer.concat([header, json, bin]);
}

function glbChunk(data, type, pad) {
    const length = Math.ceil(data.length / 4) * 4;
    const chunk = Buffer.alloc(8 + length, pad);
    chunk.writeUInt32LE(length, 0);
    chunk.writeUInt32LE(type, 4);
    data.copy(chunk, 8);
    return chunk;
}

function rgbaPng(width, height, sample) {
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width, 0);
    header.writeUInt32BE(height, 4);
    header[8] = 8;
    header[9] = 6;
    const stride = width * 4 + 1;
    const bytes = Buffer.alloc(stride * height);
    for (let y = 0; y < height; y++) {
        for (let x = 0; x < width; x++) bytes.set(sample(x, y), y * stride + x * 4 + 1);
    }
    return Buffer.concat([Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]),
        pngChunk('IHDR', header), pngChunk('IDAT', deflateSync(bytes)), pngChunk('IEND', Buffer.alloc(0))]);
}

function pngChunk(name, bytes) {
    const chunk = Buffer.alloc(bytes.length + 12);
    chunk.writeUInt32BE(bytes.length);
    chunk.write(name, 4);
    bytes.copy(chunk, 8);
    let crc = 0xffffffff;
    for (const byte of chunk.subarray(4, 8 + bytes.length)) {
        crc ^= byte;
        for (let bit = 0; bit < 8; bit++) crc = crc & 1 ? 0xedb88320 ^ (crc >>> 1) : crc >>> 1;
    }
    chunk.writeUInt32BE((~crc) >>> 0, 8 + bytes.length);
    return chunk;
}

function hash(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

async function openProject(view, manifest) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("PBR Qualification")',
        'native PBR workspace');
    await view.resize(1580, 920);
}

async function play(view) {
    await view.click('workspace-toolbar button', {label: 'Play'});
    await view.waitFor(viewportState + '.then(s => s.settings.view === "game")', 'native Editor Game surface');
    return view.waitFor(viewport + '.then(s => s.visible && !s.error && s.draw_calls >= 8 && s)',
        'the PBR material grid rendered in Editor Play');
}

async function catalogEntry(source, path) {
    const catalog = JSON.parse(await readFile(join(source, 'assets', 'asset-catalog.json'), 'utf8'));
    const entry = catalog.assets.find(asset => asset.path === path);
    assert.ok(entry, `Registered asset ${path}`);
    return entry;
}

async function importMask(view, pid, source, maskSource) {
    await view.openAssets();
    await view.click(`${assetTools} button`, {label: 'Import'});
    await view.click(`${assetTools} button`, {label: 'Import Particle Sprite…'});
    await chooseNativeFile(pid, 'Import Particle Sprite', maskSource);
    await view.fill(`${assetTools} dialog[open] .fields input`, maskPath);
    await view.click(`${assetTools} dialog[open] button`, {label: 'Apply Asset Operation'});
    await view.waitFor(`!document.querySelector('${assetTools} dialog[open]')`, 'registered weathering texture');
    const entry = await catalogEntry(source, maskPath);
    assert.equal(entry.kind, 'texture');
    assert.equal(entry.fingerprint, hash(await readFile(maskSource)));
    return entry.id;
}

async function reimportEmission(view, pid, source, replacement) {
    const before = await catalogEntry(source, emissionPath);
    assert.equal(before.kind, 'model');
    await view.openAssets();
    await view.click('editor-assets-panel button', {label: 'Entire project'});
    await view.fill('input[aria-label="Search Assets"]', 'emissive.glb');
    await view.click(`.asset-grid button[data-asset-id=${JSON.stringify(before.id)}]`);
    await view.click(`${assetTools} button`, {label: 'Reimport GLB…'});
    await chooseNativeFile(pid, 'Import binary glTF model', replacement);
    await view.waitFor(`document.querySelector('${assetTools}')?.textContent.includes('Asset reimported with its existing identity.')`,
        'native GLB reimport publishes the candidate');
    const after = await catalogEntry(source, emissionPath);
    assert.equal(after.id, before.id);
    assert.equal(after.revision, before.revision + 1);
    assert.equal(after.fingerprint, hash(await readFile(replacement)));
    assert.notEqual(after.fingerprint, before.fingerprint);
    assert.deepEqual(after.meshes.map(mesh => mesh.identity.id), before.meshes.map(mesh => mesh.identity.id));
    return {id: before.id, previous: before.fingerprint, fingerprint: after.fingerprint, revision: after.revision};
}

async function chooseNativeFile(pid, title, path) {
    assert.ok(Number.isInteger(pid) && pid > 0);
    assert.ok(isAbsolute(path));
    const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', '-c', fileDialogScript, String(pid), title, path], {timeout: 12_000, windowsHide: true});
    assert.equal(JSON.parse(stdout).pid, pid);
}

// Bind the Win32 file picker to the disposable packaged Editor's PID and
// exact dialog title before selecting a generated fixture file.
const fileDialogScript = String.raw`
import ctypes as c
from ctypes import wintypes as w
import json, pathlib, sys, time

pid, title, path = int(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3]).resolve(strict=True)
assert path.is_file() and path.suffix.lower() in ('.glb', '.png')
user = c.WinDLL('user32', use_last_error=True)
visit = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [visit, w.LPARAM]
user.EnumChildWindows.argtypes = [w.HWND, visit, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.IsWindowVisible.argtypes = [w.HWND]
user.GetParent.argtypes = [w.HWND]
user.GetParent.restype = w.HWND
user.GetDlgItem.argtypes = [w.HWND, c.c_int]
user.GetDlgItem.restype = w.HWND
user.GetDlgCtrlID.argtypes = [w.HWND]
user.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, c.c_void_p]
user.SendMessageW.restype = w.LPARAM
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]

def value(function, hwnd):
    result = c.create_unicode_buffer(260)
    function(hwnd, result, len(result))
    return result.value

def owner(hwnd):
    result = w.DWORD()
    user.GetWindowThreadProcessId(hwnd, c.byref(result))
    return result.value

def dialog():
    found = []
    @visit
    def see(hwnd, _):
        if owner(hwnd) == pid and user.IsWindowVisible(hwnd) and value(user.GetWindowTextW, hwnd) == title and value(user.GetClassNameW, hwnd) == '#32770':
            found.append(hwnd)
        return True
    user.EnumWindows(see, 0)
    return found[0] if len(found) == 1 else None

def file_edit(hwnd):
    found = []
    @visit
    def see(child, _):
        if owner(child) == pid and value(user.GetClassNameW, child) == 'Edit' and user.IsWindowVisible(child):
            parent = user.GetParent(child)
            while parent and parent != hwnd:
                if user.GetDlgCtrlID(parent) == 1148 or value(user.GetClassNameW, parent) == 'ComboBoxEx32':
                    found.append(child)
                    break
                parent = user.GetParent(parent)
        return True
    user.EnumChildWindows(hwnd, see, 0)
    return found[0] if len(found) == 1 else None

deadline = time.monotonic() + 9
while time.monotonic() < deadline:
    hwnd = dialog()
    edit = file_edit(hwnd) if hwnd else None
    button = user.GetDlgItem(hwnd, 1) if hwnd else None
    if edit and button and owner(button) == pid:
        text = c.create_unicode_buffer(str(path))
        if not user.SendMessageW(edit, 0x000c, 0, c.cast(text, c.c_void_p)):
            raise RuntimeError('The file picker did not accept the fixture path')
        if not user.PostMessageW(hwnd, 0x0111, 1, button):
            raise RuntimeError('The file picker did not accept the Open command')
        print(json.dumps({'pid': pid}))
        break
    time.sleep(.07)
else:
    raise RuntimeError('Could not find the scoped file picker and filename edit: ' + title)
`;

function weathering(maskId) {
    return {metallic: 0, roughness: .66, weathering: {mask_asset_id: maskId, base_color_linear: [.03, .07, .8],
        metallic: 0, roughness: .89, strength: 1}};
}

function materialOf(scene, key) {
    const entity = scene.document.entities.find(entity => entity.key === key);
    return entity?.material?.pbr ?? entity?.components?.find(component => component.data.kind === 'mesh_renderer')?.data.material?.pbr;
}

function statePredicate(key, present, maskId) {
    return `const card = s.document.entities.find(entity => entity.key === ${JSON.stringify(key)});
        const pbr = card?.material?.pbr ?? card?.components?.find(c => c.data.kind === 'mesh_renderer')?.data.material?.pbr;
        return ${present ? `pbr?.weathering?.mask_asset_id === ${JSON.stringify(maskId)}` : '!pbr'};`;
}

function field(label, type) {
    return `[...document.querySelectorAll('${pbrFields} input${type === 'checkbox' ? '[type="checkbox"]' : ':not([type="checkbox"])'}')]
        .find(input => input.getAttribute('aria-label') === ${JSON.stringify(label)} ||
            input.closest('label')?.textContent?.trim() === ${JSON.stringify(label)})`;
}

async function input(view, label, type, value) {
    const expression = field(label, type);
    await view.waitFor(`!!(${expression}) && !(${expression}).matches(':disabled')`, label);
    await view.evaluate(`(${expression}).dataset.pbrTestField = ${JSON.stringify(label)}`);
    const selector = `${pbrFields} input[data-pbr-test-field=${JSON.stringify(label)}]`;
    if (type === 'checkbox') await view.click(selector);
    else await view.fill(selector, String(value));
}

async function addWeathering(view, key, maskId) {
    await view.click(`scene-entities-panel [role="treeitem"][data-key=${JSON.stringify(key)}]`);
    await view.waitFor(snapshot + `.then(s => s.selection[0] === ${JSON.stringify(key)})`, `selected card ${key}`);
    await view.click('inspector-panel button', {label: 'Edit Mesh Renderer'});
    await input(view, 'PBR material', 'checkbox');
    await input(view, 'Weathering layer', 'checkbox');
    const picker = `${pbrFields} editor-search-picker input[placeholder="Find a project PNG Texture…"]`;
    await view.fill(picker, 'weathering-ramp');
    await view.waitFor(`!!document.querySelector('${pbrFields} editor-search-picker [role="option"][aria-selected="true"]')`,
        'registered linear PNG mask');
    await view.key('Enter', {code: 'Enter', windowsVirtualKeyCode: 13});
    for (const [label, value] of Object.entries({Metallic: 0, Roughness: .66,
        'Mask strength': 1, 'Weathering metallic': 0, 'Weathering roughness': .89,
        'Weathering red': .03, 'Weathering green': .07, 'Weathering blue': .8})) await input(view, label, 'number', value);
    await view.click('inspector-panel button', {label: 'Apply Component'});
    await view.waitFor(snapshot + `.then(s => {${statePredicate(key, true, maskId)}})`, `authored weathering on ${key}`);
    await view.waitFor('!document.querySelector("inspector-panel .component-form")', 'PBR component edit acknowledged');
    assert.deepEqual(materialOf(await view.invoke('editor_snapshot'), key), weathering(maskId));
}

function captureEnvironment(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-105'};
}

async function capture(directory, after, accept = () => true) {
    const deadline = Date.now() + 12_000;
    while (Date.now() < deadline) {
        const frames = (await readdir(directory)).filter(name => /^\d+\.ppm$/.test(name))
            .map(name => parseInt(name, 10)).filter(index => index > after).sort((a, b) => b - a);
        for (const index of frames) {
            const bytes = await readFile(join(directory, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
            if (!header) continue;
            const width = Number(header[1]), height = Number(header[2]);
            if (bytes.length !== header[0].length + width * height * 3) continue;
            const frame = {index, width, height, bytes, pixels: bytes.subarray(header[0].length)};
            if (accept(frame)) return frame;
        }
        await delay(60);
    }
    throw new Error('No new complete native material frame at the expected view in ' + directory);
}

async function measure(directory, evidence, label, after, expected, reimported) {
    const frame = await capture(directory, after, isGameCameraFrame);
    await writeFile(join(evidence, `${label}.ppm`), frame.bytes);
    const probes = {
        weatherABase: offset('weather-a', -.47), weatherACoat: offset('weather-a', .47),
        weatherBBase: offset('weather-b', -.47), weatherBCoat: offset('weather-b', .47),
        emissionLeft: offset('emission', -.44), emissionRight: offset('emission', .44),
        emissionTwinLeft: offset('emission-twin', -.44), emissionTwinRight: offset('emission-twin', .44),
        // The slanted light shifts the solid half's shadow behind the hole.
        // The bright sample lies beyond that shadow, beneath a clear texel.
        cutoutSolid: offset('cutout', -.44), cutoutHole: [2.96, 5.05, 1.5], cutoutShadow: [2.43, 5.05, 1.5],
        dielectric: pbrSwatches.dielectric, metal: pbrSwatches.metal,
        filteredFar: pbrSwatches['filtered-far'], legacyFar: pbrSwatches['legacy-far'],
        filteredNear: pbrSwatches['filtered-near'], legacyNear: pbrSwatches['legacy-near'],
    };
    const samples = Object.fromEntries(Object.entries(probes).map(([name, point]) =>
        [name, readProbe(frame, point, name.endsWith('Far') || name.endsWith('Near') ? 15 : 5)]));
    const matchingSurface = expected?.width === frame.width && expected?.height === frame.height;
    const result = {index: frame.index, width: frame.width, height: frame.height, samples,
        ...(matchingSurface && expected?.draw_calls !== undefined ? {drawCalls: expected.draw_calls, gpuTimeMs: expected.gpu_time_ms} : {})};
    await writeFile(join(evidence, `${label}-samples.json`), JSON.stringify(result, null, 2) + '\n');
    const {weatherABase, weatherACoat, weatherBBase, weatherBCoat, emissionLeft, emissionRight,
        emissionTwinLeft, emissionTwinRight,
        cutoutSolid, cutoutHole, cutoutShadow, dielectric, metal, filteredFar, legacyFar, filteredNear, legacyNear} = samples;
    for (const [baseline, coated] of [[weatherABase, weatherACoat], [weatherBBase, weatherBCoat]]) {
        assert.ok(coated.mean[2] - coated.mean[0] > 25 && coated.mean[2] - baseline.mean[2] > 16, `${label} uses the mask's red-channel ramp`);
    }
    for (const [left, right] of [[emissionLeft.mean, emissionRight.mean], [emissionTwinLeft.mean, emissionTwinRight.mean]]) {
        if (reimported) {
            assert.ok(left[2] > left[0] + 35 && right[0] > right[2] + 35 && right[1] > right[2] + 35,
                `${label} shows the replacement blue and yellow emission texels on both instances`);
        } else {
            assert.ok(left[0] > left[1] + 35 && right[1] > right[0] + 35,
                `${label} shows the original red and green emission texels on both instances`);
        }
    }
    assert.ok(cutoutSolid.mean[0] > cutoutSolid.mean[1] + 20 && cutoutHole.mean[1] > cutoutHole.mean[0] + 22,
        `${label} keeps the solid texels and exposes the back plate through the masked texels`);
    assert.ok(cutoutShadow.mean[1] > cutoutShadow.mean[0] + 16 && cutoutHole.luminance > cutoutShadow.luminance + 15,
        `${label} casts the solid edge while allowing light through the masked part`);
    assert.ok(Math.abs(dielectric.luminance - metal.luminance) > 9, `${label} distinguishes the dielectric and metal material responses`);
    assert.ok(legacyFar.deviation > 12 && filteredFar.deviation < legacyFar.deviation * .55,
        `${label} distant mip samples vary less than matched base-level samples: ${filteredFar.deviation} vs ${legacyFar.deviation}`);
    assert.ok(filteredNear.deviation > filteredFar.deviation + 5 && legacyNear.deviation > 10,
        `${label} preserves visible texture variation in the near cards`);
    return result;
}

function isGameCameraFrame(frame) {
    // Scene images can arrive after the Play acknowledgment, even at the
    // same resolution. Require both neutral cards at the authored game pose
    // before measuring any weathering, masking, emission or texture detail.
    if (frame.width < 320 || frame.height < 240) return false;
    return ['dielectric', 'metal'].every(key => {
        const {mean, luminance, deviation} = readProbe(frame, pbrSwatches[key], 3);
        return luminance > 32 && Math.max(...mean) - Math.min(...mean) < 3 && deviation < 5;
    });
}

function offset(key, x) {
    const [origin, y, z] = pbrSwatches[key];
    return [origin + x, y, z];
}

function readProbe({width, height, pixels}, [x, y, z], halfWidth) {
    const [cx, cy, cz] = camera.position;
    const focal = height / (2 * Math.tan(camera.vertical_fov / 2) * (cz - z));
    const column = Math.round(width / 2 + (x - cx) * focal);
    const row = Math.round(height / 2 - (y - cy) * focal);
    assert.ok(column >= halfWidth && column < width - halfWidth && row >= halfWidth && row < height - halfWidth);
    const channels = [0, 0, 0];
    let sum = 0, squares = 0;
    for (let dy = -halfWidth; dy <= halfWidth; dy++) {
        for (let dx = -halfWidth; dx <= halfWidth; dx++) {
            const index = ((row + dy) * width + column + dx) * 3;
            for (let channel = 0; channel < 3; channel++) channels[channel] += pixels[index + channel];
            const luminance = .2126 * pixels[index] + .7152 * pixels[index + 1] + .0722 * pixels[index + 2];
            sum += luminance;
            squares += luminance * luminance;
        }
    }
    const count = (2 * halfWidth + 1) ** 2;
    const luminance = sum / count;
    return {column, row, mean: channels.map(channel => channel / count), luminance,
        deviation: Math.sqrt(Math.max(0, squares / count - luminance * luminance))};
}

async function installedPlayer(installation, evidence) {
    const executable = join(installation, 'game.exe');
    assert.equal(hash(await readFile(executable)), hash(await readFile(join(packageDirectory, 'release', 'player', 'game.exe'))));
    const cwd = join(evidence, 'independent-player');
    const frames = join(evidence, 'player-frames');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const child = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...paths, ...captureEnvironment(frames), ENGINE_METRICS: '1'}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('exit', code => resolve({code}));
    });
    const deliver = async action => {
        const {stdout} = await execute(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', nativePointer, String(child.pid), executable, action], {timeout: 6000, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
    };
    try {
        await capture(frames, -1);
        await deliver('player-route-focus');
        const result = await measure(frames, evidence, 'standalone-player', -1, undefined, true);
        await deliver('player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(24_000, {timeout: true}, {ref: false})]), {code: 0},
            'The standalone Player exits normally after its scoped WM_CLOSE');
        const sessions = await readdir(paths.ENGINE_LOG_DIR, {withFileTypes: true});
        for (const session of sessions.filter(entry => entry.isDirectory())) {
            const folder = join(paths.ENGINE_LOG_DIR, session.name);
            const reports = (await readdir(folder)).filter(name => /^vulkan-metrics-\d+\.json$/.test(name));
            if (reports.length) {
                const {totals, frame, closed} = JSON.parse(await readFile(join(folder, reports[0]), 'utf8'));
                result.metrics = {totals, frame, closed};
                break;
            }
        }
        return result;
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
    }
}
