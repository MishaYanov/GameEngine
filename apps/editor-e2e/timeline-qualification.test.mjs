import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, unlink, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import test from 'node:test';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';
import {digest} from './environment-acoustics-fixture.mjs';

const exec = promisify(execFile);
const title = 'Courtyard Timeline Qualification';
const subtitle = 'COURTYARD SIGNAL';
const model = {id: 'c52973e5-b794-4f12-8899-5530060ae523', kind: 'model', path: 'models/signal.glb',
    meshes: [{index: 0, name: 'Signal plate', primitives: 1}]};
const sound = {id: 'fef5061e-a8a8-4981-b519-66920ef872db', kind: 'audio_clip', path: 'audio/signal.wav'};
const scenePath = 'scenes/main.json';
const lens = {vertical_fov: .9, near: .1, far: 40};
const sequences = {
    assets: [{id: 'signal', schema_version: 1, duration_ms: 2500, cues: [
        {at_ms: 0, action: {kind: 'camera_cut', role: 'shot'}},
        {at_ms: 500, action: {kind: 'play_clip', role: 'performer', clip_index: 1}},
        {at_ms: 750, action: {kind: 'audio', role: 'sound'}},
        {at_ms: 750, action: {kind: 'subtitle', text: subtitle, duration_ms: 1350}},
    ]}],
    instances: [{id: 'courtyard-signal', scene_id: 'main', sequence_id: 'signal', once_per_entry: true,
        trigger: {sensor: 'sensor', actor: 'trigger-actor'}, bindings: {shot: 'shot', performer: 'performer', sound: 'speaker'}}],
};

function component(id, kind, fields) {
    return {id, schema_version: 1, enabled: true, data: {kind, ...fields}};
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, transform: {position, rotation: [0, 0, 0], scale}, components};
}

function glb() {
    const chunks = [];
    const bufferViews = [];
    const accessors = [];
    let byteLength = 0;
    function accessor(values, format, count, type, limits) {
        const chunk = Buffer.from(new format(values).buffer);
        assert.equal(chunk.length % 4, 0);
        bufferViews.push({buffer: 0, byteOffset: byteLength, byteLength: chunk.length});
        byteLength += chunk.length;
        chunks.push(chunk);
        accessors.push({bufferView: bufferViews.length - 1, componentType: format === Float32Array ? 5126 : 5123,
            count, type, ...limits});
        return accessors.length - 1;
    }
    const position = accessor([-.45, -.42, 0, .45, -.42, 0, .45, .42, 0, -.45, .42, 0], Float32Array,
        4, 'VEC3', {min: [-.45, -.42, 0], max: [.45, .42, 0]});
    const normal = accessor(Array.from({length: 4}, () => [0, 0, 1]).flat(), Float32Array, 4, 'VEC3');
    const joints = accessor(Array(16).fill(0), Uint16Array, 4, 'VEC4');
    const weights = accessor(Array.from({length: 4}, () => [1, 0, 0, 0]).flat(), Float32Array, 4, 'VEC4');
    const indices = accessor([0, 1, 2, 0, 2, 3], Uint16Array, 6, 'SCALAR');
    const time = accessor([0, 1.1], Float32Array, 2, 'SCALAR', {min: [0], max: [1.1]});
    const clips = [['Idle', 0], ['Slide right', 3.2]].map(([name, x]) => ({name,
        channels: [{sampler: 0, target: {node: 1, path: 'translation'}}],
        samplers: [{interpolation: 'LINEAR', input: time, output: accessor([0, 0, 0, x, 0, 0], Float32Array, 2, 'VEC3')}],
    }));
    const json = Buffer.from(JSON.stringify({asset: {version: '2.0'}, scene: 0,
        scenes: [{nodes: [0, 1]}], nodes: [{name: 'Signal plate', mesh: 0, skin: 0}, {name: 'Slide joint'}],
        skins: [{joints: [1], skeleton: 1}], meshes: [{name: 'Signal plate', primitives: [{indices, material: 0,
            attributes: {POSITION: position, NORMAL: normal, JOINTS_0: joints, WEIGHTS_0: weights}}]}],
        materials: [{doubleSided: true, emissiveFactor: [0, .85, .9], pbrMetallicRoughness: {baseColorFactor: [0, .5, .7, 1]}}],
        animations: clips, accessors, bufferViews, buffers: [{byteLength}],
    }));
    const padded = Buffer.concat([json, Buffer.alloc((4 - json.length % 4) % 4, 32)]);
    const header = Buffer.alloc(20);
    header.write('glTF');
    header.writeUInt32LE(2, 4);
    header.writeUInt32LE(28 + padded.length + byteLength, 8);
    header.writeUInt32LE(padded.length, 12);
    header.write('JSON', 16);
    const binary = Buffer.alloc(8);
    binary.writeUInt32LE(byteLength);
    binary.write('BIN\0', 4);
    return Buffer.concat([header, padded, binary, ...chunks]);
}

function wave() {
    const rate = 16000;
    const samples = rate / 3 | 0;
    const bytes = Buffer.alloc(44 + samples * 2);
    bytes.write('RIFF');
    bytes.writeUInt32LE(bytes.length - 8, 4);
    bytes.write('WAVEfmt ', 8);
    bytes.writeUInt32LE(16, 16);
    bytes.writeUInt16LE(1, 20);
    bytes.writeUInt16LE(1, 22);
    bytes.writeUInt32LE(rate, 24);
    bytes.writeUInt32LE(rate * 2, 28);
    bytes.writeUInt16LE(2, 32);
    bytes.writeUInt16LE(16, 34);
    bytes.write('data', 36);
    bytes.writeUInt32LE(samples * 2, 40);
    for (let index = 0; index < samples; index++) {
        const value = Math.sin(index * 2 * Math.PI * 720 / rate) * Math.sin(index * Math.PI / samples) ** 2;
        bytes.writeInt16LE(Math.round(3000 * value), 44 + index * 2);
    }
    return bytes;
}

async function writeTimelineFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['scenes', 'models', 'audio'].map(dir => mkdir(join(assets, dir), {recursive: true})));
    const signal = glb();
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const catalog = await Promise.all([[model, signal], [sound, wave()]].map(async ([record, bytes]) => {
        await writeFile(join(assets, record.path), bytes);
        return {...record, revision: 1, fingerprint: digest(bytes), bytes: bytes.length};
    }));
    const camera = (key, x) => entity(key, [x, 0, 7], [component('camera', 'camera', {settings: {lens, rig: {mode: 'fixed'}}})]);
    const document = {schema_version: 8, default_game_camera: 'default', lights: [], bindings: {},
        environment: {ambient_linear: [.45, .45, .45]}, entities: [
            camera('default', 0), camera('shot', 2),
            entity('landmark', [2, -.95, 0], [component('mesh', 'mesh_renderer', {model_path: 'models/cube.glb',
                material: {base_color_factor: [.95, .02, .08, 1]}})], [.7, .7, .7]),
            entity('performer', [0, 0, 0], [component('mesh', 'mesh_renderer', {model_path: model.path, asset_id: model.id, mesh_index: 0}),
                component('animation', 'animation', {settings: {source: {asset_id: model.id, expected_sha256: digest(signal),
                    scene_index: 0, mesh_node: 0, skin_index: 0}, playback: {kind: 'single_clip', clip_index: 0, looping: true},
                    speed_numerator: 1, speed_denominator: 1}})]),
            entity('speaker', [0, 0, 0], [component('audio', 'audio_source', {settings: {clip: {asset: sound.id},
                gain: .3, loop: false, playback: 'on_event', bus: 'effects'}})]),
            entity('sensor', [0, -5, 0], [component('sensor', 'collider', {collider: {kind: 'box', half_extents: [1, 1, 1],
                offset: [0, 0, 0], interaction: {sensor: true}}})]),
            entity('trigger-actor', [0, -5, 0], [component('body', 'collider', {collider: {kind: 'sphere', radius: .3, offset: [0, 0, 0]}})]),
        ]};
    const project = {schema_version: 3, name: title, fixed_hz: 30, max_catchup_steps: 8, startup_scene_id: 'main',
        behaviors: [], scenes: [{id: 'main', asset_path: scenePath}]};
    const manifest = join(root, 'project.json');
    await Promise.all([writeFile(manifest, JSON.stringify(project)), writeFile(join(assets, scenePath), JSON.stringify(document)),
        writeFile(join(assets, 'models/cube.glb'), cube),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: catalog}))]);
    return manifest;
}

const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const headless = process.env.GAME_ENGINE_EDITOR_E2E_HEADLESS;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const dialog = 'editor-scene-flow dialog[open]';
const pointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer && headless;

test('A saved four-track Timeline plays in Editor Play and an independent Windows Player', {
    skip: configured ? false : 'Set the Editor package, output root, headless runner and Vulkan screenshot layer',
    timeout: 125_000,
}, async () => {
    assert.ok([outputRoot, screenshotLayer, headless].every(isAbsolute));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'cinematic-'));
    const source = join(evidence, 'source');
    const manifest = await writeTimelineFixture(source);
    const frames = join(evidence, 'editor-frames');
    const destination = join(evidence, 'export');
    await Promise.all([mkdir(frames), mkdir(destination)]);
    const report = {candidate: {editor: digest(await readFile(join(packageDirectory, 'game-engine-editor.exe'))),
        player: digest(await readFile(join(packageDirectory, 'release/player/game.exe'))),
        headless: digest(await readFile(headless))}};
    let installation;
    await withEditor('timeline-authoring', async ({view, root, pid}) => {
        report.editorLog = join(root, 'logs');
        await openWorkspace(view, manifest);
        await view.resize(1280, 800);
        await authorTimeline(view);
        await view.waitFor(snapshot + '.then(s => s.project_dirty && s.project.sequences?.instances[0]?.id === "courtyard-signal")',
            'native Timeline changes');
        await view.click('workspace-toolbar button', {label: 'Save All'});
        const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved Timeline');
        assert.deepEqual(saved.project.sequences, sequences);
        assert.deepEqual((await readJson(manifest)).sequences, sequences);
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: saved.revision, discardUnsaved: false});
        await view.evaluate('location.reload(); true');
        const reopened = await view.waitFor(snapshot + '.then(s => !s.project_dirty && s.project.sequences?.instances.length === 1 && s)',
            'Timeline reopened from disk');
        assert.deepEqual(reopened.project.sequences, sequences);
        const previous = Math.max(-1, ...await frameIndices(frames));
        const collector = frameCollector(frames, evidence, 'editor', previous);
        try {
            await view.click('workspace-toolbar button', {label: 'Play'});
            const active = await view.waitFor(viewport + '.then(s => s.game_status?.sequence?.instance === "courtyard-signal" && s.game_status)',
                'cutscene started in native Editor Play');
            const caption = await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(active.run_id)} &&
                s.game_status.sequence?.subtitle === ${JSON.stringify(subtitle)} && s.game_status.sequence)`, 'native Editor subtitle');
            await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(active.run_id)} && !s.game_status.sequence)`,
                'native Editor cinematic completed');
            await delay(300);
            await view.click('workspace-toolbar button', {label: 'Stop'});
            const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Editor returned to authoring');
            assert.deepEqual(stopped.project.sequences, sequences);
            report.editor = {caption, audio: await waitFor(() => retiredAudio(report.editorLog, pid), 'Editor audio cue output')};
            const build = await view.evaluate(`window.__TAURI_INTERNALS__.invoke('editor_prepare_project_build',
                ${JSON.stringify({expectedRevision: stopped.revision, destination})}).catch(error => ({error: String(error)}))`);
            assert.equal(build.error, undefined, build.error);
            installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        } finally {
            report.editorFrames = await collector.stop();
        }
    }, {openSample: false, environment: captureEnvironment(frames)});

    assert.equal(relative(evidence, await realpath(source)), 'source');
    assert.deepEqual((await readJson(join(installation.path, 'project.json'))).sequences, sequences);
    const exportedCatalog = await readJson(join(installation.path, 'assets/asset-catalog.json'));
    for (const {id, path} of [model, sound]) {
        const entry = exportedCatalog.assets.find(asset => asset.id === id);
        assert.equal(digest(await readFile(join(installation.path, 'assets', path))), entry?.fingerprint);
    }
    await rename(source, join(evidence, 'source-unavailable'));
    report.player = await runPlayer(installation.path, evidence, report.candidate.player);
    report.exported = installation.path;
    const mid = await inspectInstalled(installation.path, evidence, 'during', 39);
    const after = await inspectInstalled(installation.path, evidence, 'after', 90);
    assert.deepEqual(mid.camera_runtime.pose.position, [2, 0, 7]);
    assert.equal(mid.play_status.sequence.subtitle, subtitle);
    const {cause, voice, tick} = mid.scene_audio_events.find(event => event.kind === 'trigger').onset;
    assert.deepEqual(cause, {kind: 'sequence', instance: 'courtyard-signal', cue: 2});
    assert.equal(voice.clip, sound.id);
    assert.deepEqual(after.camera_runtime.pose.position, [0, 0, 7]);
    assert.equal(after.play_status.sequence, undefined);
    assert.equal(after.scene_audio_events.filter(event => event.kind === 'trigger').length, 1);
    report.headless = {during: mid.camera_runtime.pose.position, after: after.camera_runtime.pose.position,
        subtitle: mid.play_status.sequence.subtitle, audio: {cause, clip: voice.clip, tick}};
    await writeFile(join(evidence, 'cinematic-report.json'), JSON.stringify(report, null, 2) + '\n');
    verifyVisualRoute(report.editorFrames, 'Editor Play', false);
    verifyVisualRoute(report.player.frames, 'Player', true);
    console.log(`Timeline qualification evidence: ${evidence}`);
});

async function openWorkspace(view, manifest) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(title)})`, 'Timeline workspace');
}

async function authorTimeline(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Flow…'});
    await view.click(`${dialog} button`, {label: 'Timelines'});
    await view.click(`${dialog} button`, {label: 'Add Timeline'});
    await fillLabel(view, dialog, 'Timeline ID', 'signal');
    await fillLabel(view, dialog, 'Duration (ms)', 2500);
    for (const [{at_ms, action}, index] of sequences.assets[0].cues.map((cue, index) => [cue, index])) {
        if (index) await view.click(`${dialog} button`, {label: 'Add Cue'});
        const scope = `${dialog} fieldset.edit-grid.wide:nth-of-type(${index + 1})`;
        await fillLabel(view, scope, 'Time (ms)', at_ms);
        await view.evaluate(`(() => {const field = document.querySelector(${JSON.stringify(scope + ' select')});
            field.value = ${JSON.stringify(action.kind)};
            field.dispatchEvent(new Event('input', {bubbles: true}));
            field.dispatchEvent(new Event('change', {bubbles: true})); return true;})()`);
        if (action.role) await fillLabel(view, scope, 'Role ID', action.role);
        if (action.kind === 'play_clip') await fillLabel(view, scope, 'Clip index', action.clip_index);
        if (action.kind === 'subtitle') {
            await fillLabel(view, scope, 'Subtitle', action.text);
            await fillLabel(view, scope, 'Subtitle duration (ms)', action.duration_ms);
        }
    }
    await view.click(`${dialog} button`, {label: 'Add Scene Instance'});
    await fillLabel(view, dialog, 'Instance ID', 'courtyard-signal');
    await fillLabel(view, dialog, 'Entry sensor', 'sensor');
    await fillLabel(view, dialog, 'Triggering actor', 'trigger-actor');
    for (const [role, key] of Object.entries(sequences.instances[0].bindings)) {
        await fillLabel(view, dialog, `${role} object`, key);
    }
    await view.click(`${dialog} button`, {label: 'Apply Scene Flow'});
}

async function fillLabel(view, scope, label, value) {
    const field = `[...document.querySelectorAll(${JSON.stringify(scope + ' input')})].find(input =>
        input.closest('label')?.firstChild?.textContent?.trim() === ${JSON.stringify(label)} && !input.matches(':disabled'))`;
    await view.waitFor(`!!(${field})`, label);
    await view.evaluate(`(${field}).dataset.timelineField = ${JSON.stringify(label)}`);
    await view.fill(`${scope} input[data-timeline-field=${JSON.stringify(label)}]`, String(value));
}

function captureEnvironment(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot', VK_SCREENSHOT_DIR: frames,
        VK_SCREENSHOT_FRAMES: '0-220-3', ENGINE_LOG_MODE: 'debug'};
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}

async function waitFor(probe, label, timeout = 12_000) {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
        const value = await probe();
        if (value) return value;
        await delay(100);
    }
    throw new Error(`Timed out waiting for ${label}`);
}

async function inspectInstalled(installation, evidence, label, steps) {
    const output = join(evidence, `headless-${label}.json`);
    await exec(headless, ['--project', join(installation, 'project.json'), '--steps', String(steps), '--output', output],
        {windowsHide: true, env: {...process.env, ENGINE_LOG_DIR: join(evidence, 'headless-logs')}});
    return readJson(output);
}

async function runPlayer(installation, evidence, playerHash) {
    const executable = join(installation, 'game.exe');
    assert.equal(digest(await readFile(executable)), playerHash);
    const cwd = join(evidence, 'independent-player');
    const frames = join(evidence, 'player-frames');
    const tracePath = join(evidence, 'player-playtrace.json');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const collector = frameCollector(frames, evidence, 'player');
    const child = spawn(executable, ['--record-playtrace', tracePath], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...paths, ...captureEnvironment(frames)}});
    const exited = new Promise(resolve => { child.once('error', error => resolve({error})); child.once('exit', code => resolve({code})); });
    try {
        await waitFor(() => collector.frames().length && child.exitCode === null, 'independent Player draw');
        const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', pointer, String(child.pid), executable, 'player-route-focus'], {timeout: 6500, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
        await waitFor(() => {
            const frames = collector.frames();
            const caption = frames.find(frame => frame.caption && frame.performerX > .55);
            return caption && frames.some(frame => frame.index > caption.index && isRestored(frame));
        }, 'Player restored its default camera, idle actor and HUD', 22_000);
        await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', pointer, String(child.pid), executable, 'player-route-close'], {timeout: 6500, windowsHide: true});
        assert.deepEqual(await Promise.race([exited, delay(12000, {timeout: true}, {ref: false})]), {code: 0});
        const audio = await waitFor(() => retiredAudio(paths.ENGINE_LOG_DIR, child.pid), 'cinematic-only audio output');
        const trace = await readJson(tracePath);
        const ticks = trace.actions.filter(action => action.type === 'tick').reduce((sum, action) => sum + action.count, 0);
        assert.ok(ticks >= 76, `Independent Player only simulated ${ticks} ticks`);
        return {audio, ticks, tracePath, frames: await collector.stop()};
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await collector.stop();
        await Promise.race([exited, delay(600)]);
    }
}

async function retiredAudio(logsRoot, pid) {
    for (const session of await readdir(logsRoot)) {
        if (!session.includes(`-${pid}-`)) continue;
        for (const segment of (await readdir(join(logsRoot, session))).filter(name => /^\d+\.jsonl$/.test(name))) {
            const lines = (await readFile(join(logsRoot, session, segment), 'utf8')).split('\n').slice(0, -1);
            for (const line of lines) {
                const record = JSON.parse(line);
                if (record.component !== 'audio::scene') continue;
                assert.doesNotMatch(record.message, /Scene audio output (?:stopped|could not close cleanly)/);
                const match = /Scene audio output closed: submitted_blocks=(\d+), completed_blocks=(\d+), underruns=(\d+), peak_refill_ns=(\d+)/.exec(record.message);
                if (!match || Number(match[2]) < 2) continue;
                const [submitted, completed, underruns, peakRefillNs] = match.slice(1).map(Number);
                assert.ok(submitted >= completed && peakRefillNs > 0);
                return {submitted, completed, underruns, peakRefillNs};
            }
        }
    }
    return null;
}

async function frameIndices(dir) {
    return (await readdir(dir)).filter(name => /^\d+\.ppm$/.test(name)).map(name => Number.parseInt(name, 10)).sort((a, b) => a - b);
}

function frameCollector(dir, evidence, label, start = -1) {
    const frames = [];
    let running = true;
    const work = (async () => {
        while (running) {
            for (const index of await frameIndices(dir)) {
                const path = join(dir, `${index}.ppm`);
                const bytes = await readFile(path);
                const frame = measureFrame(bytes);
                if (!frame) continue;
                await unlink(path);
                if (index <= start) continue;
                frames.push({index, ...frame});
                if (frame.landmarkX !== null && frame.performerX !== null) {
                    const shot = Math.abs(frame.landmarkX - .5) < .06;
                    const key = shot ? frame.performerX < .43 ? 'cut-first' : frame.performerX > .55 ? 'cut-last' : 'cut-middle' : 'default';
                    const suffix = frame.caption ? '-caption' : '';
                    await writeFile(join(evidence, `${label}-${key}${suffix}.ppm`), bytes);
                }
            }
            if (running) await delay(80);
        }
        return frames;
    })();
    work.catch(() => {});
    return {frames: () => frames, stop: () => {running = false; return work;}};
}

function measureFrame(bytes) {
    const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 100));
    if (!header) return null;
    const [width, height] = header.slice(1).map(Number);
    const pixels = bytes.subarray(header[0].length);
    if (width < 220 || height < 160 || pixels.length !== width * height * 3) return null;
    let landmark = 0;
    let landmarkSum = 0;
    let performer = 0;
    let performerSum = 0;
    for (let y = height * .3 | 0; y < height * .76; y += 3) {
        for (let x = width * .1 | 0; x < width * .9; x += 3) {
            const offset = (y * width + x) * 3;
            const red = pixels[offset];
            const green = pixels[offset + 1];
            const blue = pixels[offset + 2];
            if (red > 60 && red > green * 1.8 && red > blue * 1.4) {
                landmark++;
                landmarkSum += x / width;
            } else if (green > 85 && blue > 90 && red * 1.5 < Math.min(green, blue)) {
                performer++;
                performerSum += x / width;
            }
        }
    }
    return {width, height, landmarkX: landmark > 9 ? landmarkSum / landmark : null,
        performerX: performer > 9 ? performerSum / performer : null, caption: containsSubtitle(pixels, width, height)};
}

// Match the fixture's exact caption against the native bitmap font's 5×7 cells.
const captionGlyphs = {
    C: [14, 17, 16, 16, 16, 17, 14], O: [14, 17, 17, 17, 17, 17, 14], U: [17, 17, 17, 17, 17, 17, 14],
    R: [30, 17, 17, 30, 20, 18, 17], T: [31, 4, 4, 4, 4, 4, 4], Y: [17, 17, 10, 4, 4, 4, 4],
    A: [14, 17, 17, 31, 17, 17, 17], D: [30, 17, 17, 17, 17, 17, 30], ' ': [0, 0, 0, 0, 0, 0, 0],
    S: [15, 16, 16, 14, 1, 1, 30], I: [14, 4, 4, 4, 4, 4, 14], G: [14, 17, 16, 23, 17, 17, 15],
    N: [17, 25, 21, 19, 17, 17, 17], L: [16, 16, 16, 16, 16, 16, 31],
};

function containsSubtitle(pixels, width, height) {
    for (const dpi of [1, 1.25, 1.5, 1.75, 2, 2.25, 2.5, 3]) {
        if ((28 + subtitle.length * 12) * dpi > width || 40 * dpi > height) continue;
        let matching = 0;
        for (let index = 0; index < subtitle.length; index++) {
            const glyph = captionGlyphs[subtitle[index]];
            for (let row = 0; row < 7; row++) {
                const y = (27 + row * 2) * dpi | 0;
                for (let column = 0; column < 5; column++) {
                    const x = (29 + index * 12 + column * 2) * dpi | 0;
                    const offset = (y * width + x) * 3;
                    const light = pixels[offset] > 170 && pixels[offset + 1] > 160 && pixels[offset + 2] > 140;
                    if (light === Boolean(glyph[row] & (1 << (4 - column)))) matching++;
                }
            }
        }
        if (matching >= subtitle.length * 35 * .98) return true;
    }
    return false;
}

function isRestored(frame) {
    return frame.landmarkX > .58 && !frame.caption && frame.performerX !== null && Math.abs(frame.performerX - .5) < .06;
}

export function verifyVisualRoute(frames, host, expectPlayerHud) {
    const middle = frames.filter(frame => frame.landmarkX !== null && Math.abs(frame.landmarkX - .5) < .06 && frame.performerX !== null);
    assert.ok(middle.length >= 2, `${host} rendered the centered cut-camera landmark and visible actor`);
    const from = middle.find(frame => frame.performerX < .43);
    const to = middle.find(frame => frame.performerX > .55 && (!expectPlayerHud || frame.caption));
    assert.ok(from && to && from.index < to.index, `${host} animates the actor during the cut${expectPlayerHud ? ' under the exact subtitle' : ''}`);
    if (expectPlayerHud) {
        assert.ok(frames.some(frame => frame.index > to.index && isRestored(frame)),
            `${host} restores the default camera and idle actor and dismisses the subtitle`);
    }
}
