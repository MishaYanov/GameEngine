import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {copyFile, mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {ambiencePath, digest, sceneId, writeEnvironmentAcousticsFixture} from './environment-acoustics-fixture.mjs';

const output = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const layer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const python = process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python';
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const exec = promisify(execFile);
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const rendered = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_status")';
const projectName = 'Living Environment Gate Qualification';
const walker = 'environment-walker';
const ribbon = 'gallery-ribbon';
const ribbonAsset = 'characters/two-joint.glb';
const startZ = 7.2;
const exitZ = -1.6;
const rainTick = 600;
const clearTick = 780;
const roomZone = 'covered-walkway';
const environment = {
    lighting: {local_shadow_light: 'porch-lantern', exposure: {mode: 'adaptive', compensation_ev: 0,
        min_ev: -2, max_ev: 2, brighten_seconds: .45, darken_seconds: 2}},
    volumetric_fog: {tint_linear: [.28, .43, .66], density: .035, height_falloff: .1, base_height: 0,
        start_distance: .3, end_distance: 18, scattering_intensity: .5, phase_anisotropy: .15, quality: 'low'},
    acoustics: {zones: [{id: roomZone, bounds: {min: [-1.25, 0, .8], max: [1.25, 3, 10]}, priority: 3,
        room: {dry_gain: .8, wet_gain: .55, decay_seconds: 1.5, damping: .5}}]},
};

test('Living Environment Gate B walks from a dry acoustic room to an animated outdoor PBR and fog scene before weather cues', {
    skip: process.platform === 'win32' && packageDirectory && output && layer ? false : 'Set the stock Windows package, output root and Vulkan screenshot layer',
    timeout: 150_000,
}, async () => {
    assert.ok(isAbsolute(output) && isAbsolute(layer));
    await readFile(join(layer, 'VkLayer_screenshot.json'));
    await mkdir(output, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(output), 'gate-b-living-'));
    const source = join(evidence, 'source');
    const frames = join(evidence, 'editor-frames');
    await mkdir(frames);
    const {manifest, animation} = await writeRouteFixture(source);
    let editor, installed;

    await withEditor('gate-b-living-author', async ({view, root, pid}) => {
        const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`, 'living environment project');
        await view.resize(1480, 880);
        const before = await view.invoke('editor_snapshot');
        assertEnvironment(before.document.environment);
        const prior = Math.max(-1, ...await frameIndices(frames));
        await view.click('workspace-toolbar button', {label: 'Play'});
        const game = await view.waitFor(viewport + '.then(s => s.settings.view === "game" && s.game_status?.run_id && s.focus_position?.[2] > 7 && s)', 'the follow camera starts in the room');
        const surface = await view.waitFor(rendered + '.then(s => s.visible && !s.error && s.atmosphere_dispatches === 1 && s)', 'native volumetric dispatch in Editor Play');
        const indoor = await sampleFrame(frames, prior, evidence, 'editor-indoor', surface);
        const comparison = 'editor-game-acoustics-comparison button';
        await view.click(comparison, {label: 'Bypass Acoustics'});
        await view.waitFor(viewport + '.then(s => s.settings.acoustics_bypass)', 'dry acoustic comparison');
        await view.click(comparison, {label: 'Bypass Acoustics'});
        await view.waitFor(viewport + '.then(s => !s.settings.acoustics_bypass)', 'restored live acoustics');
        await view.send('Page.bringToFront').catch(() => undefined);
        const aperture = await pointer(pid, image, 'menu-focus');
        await pointer(pid, image, 'click', Math.round(aperture.width / 2), Math.round(aperture.height / 2));
        await pointer(pid, image, 'route-down');
        let exterior;
        try {
            exterior = await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(game.game_status.run_id)} && s.focus_position?.[2] < ${exitZ} && s)`, 'the followed local player walked out of the room');
        } finally {
            await pointer(pid, image, 'route-up');
        }
        const outside = await sampleFrame(frames, indoor.frame, evidence, 'editor-exterior', surface);
        await delay(550);
        const settled = await sampleFrame(frames, outside.frame, evidence, 'editor-exterior-settled', surface);
        assertContrast(indoor, settled, 'Editor Play');
        const ribbonMotion = await captureRibbonMotion(frames, settled, evidence, 'editor');
        const cues = await waitFor(() => readCues(join(root, 'logs'), pid), 'two native Editor weather cue commits');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const after = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'return to the authored environment');
        assert.deepEqual(after.document.environment, before.document.environment);
        const audio = await waitFor(() => readClosedAudio(join(root, 'logs'), pid), 'Editor retired native audio output');
        const destination = join(evidence, 'export');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: after.revision, destination});
        installed = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        editor = {start: game.focus_position, exterior: exterior.focus_position, indoor, outside, settled, ribbonMotion, cues, audio,
            atmosphereDispatches: surface.atmosphere_dispatches, atmosphereResolution: surface.atmosphere_resolution};
    }, {openSample: false, environment: captureEnvironment(frames)});

    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    assert.deepEqual(await readFile(join(installed.path, 'assets', ambiencePath)), await readFile(join(source, 'assets', ambiencePath)));
    assert.equal(digest(await readFile(join(installed.path, 'assets', ribbonAsset))), animation.source.expected_sha256);
    const exportedScene = await readJson(join(installed.path, 'assets', 'scenes', `${sceneId}.json`));
    assertEnvironment(exportedScene.environment);
    const ribbonComponent = exportedScene.entities.find(entity => entity.key === ribbon)?.components
        .find(value => value.data.kind === 'animation');
    assert.ok(ribbonComponent?.enabled);
    assert.deepEqual(ribbonComponent.data.settings, animation);
    assert.ok(exportedScene.entities.find(entity => entity.key === 'exterior-gallery').components
        .some(value => value.data.kind === 'mesh_renderer' && value.data.material.pbr.roughness === .64));
    await rename(original, join(evidence, 'source-unavailable'));
    const player = await runPlayer(installed.path, evidence);
    assert.deepEqual(player.cues, editor.cues);
    await writeFile(join(evidence, 'living-environment-gate-report.json'), JSON.stringify({editor, player, animation, exportPath: installed.path,
        audioScope: 'Native output completion, authored occlusion/room and live Editor bypass. PCM and listening were not measured.'}, null, 2) + '\n');
    console.log('Living Environment Gate B evidence: ' + evidence);
});

async function writeRouteFixture(root) {
    const manifest = await writeEnvironmentAcousticsFixture(root);
    const project = await readJson(manifest);
    project.name = projectName;
    project.input_profile = {schema_version: 1, movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
        actions: [{id: 'jump', key: 'space'}]};
    const profile = project.environment.profiles[0];
    profile.duration_ticks = 900;
    const [dawn, endDawn, rain, holdRain, clear] = profile.keyframes;
    endDawn.tick = 540;
    rain.tick = rainTick;
    holdRain.tick = 720;
    clear.tick = clearTick;
    dawn.values.fog_density = .035;
    endDawn.values.fog_density = .035;
    clear.values.fog_density = .035;
    const path = join(root, 'assets', 'scenes', `${sceneId}.json`);
    const scene = await readJson(path);
    const animated = await installRibbon(join(root, 'assets'));
    scene.environment = {...scene.environment, ...environment};
    scene.camera = {...scene.camera, position: [0, 1.575, startZ + .25],
        follow: {target: walker, offset: [0, .65, .25], look_offset: [0, .65, 0], smoothing_seconds: 0}};
    scene.entities.find(entity => entity.key === 'floor').components.push(box('floor-shape', [.5, .5, .5]));
    scene.lights.push({key: 'porch-lantern', name: 'Porch lantern', kind: 'point', position: [2, 2.6, -2.4],
        direction: [0, -1, 0], color: [1, .85, .61], intensity: 2, range: 7});
    const dark = [.008, .009, .014, 1];
    scene.entities.push(
        entity(walker, [0, .925, startZ], [box('body', [.2, .9, .2]),
            component('motor', {kind: 'character_controller', settings: {walk_speed: 3.8, ground_acceleration: 32,
                air_acceleration: 8, gravity: 20, max_fall_speed: 30, jump_speed: 7, ground_probe: .035,
                step_height: .15, coyote_ticks: 4, jump_buffer_ticks: 4, jump_action: 'jump'}}),
            component('input', {kind: 'player_controller', settings: {input: {kind: 'project_default'}, space: 'world', local: true}}),
        ]),
        entity('interior-left', [-1.3, 1.25, 5], [mesh(dark), box('wall-shape', [.5, .5, .5])], [.2, 2.5, 9]),
        entity('interior-right', [1.3, 1.25, 5], [mesh(dark), box('wall-shape', [.5, .5, .5])], [.2, 2.5, 9]),
        entity('interior-roof', [0, 2.6, 5], [mesh(dark)], [2.8, .2, 9]),
        entity('interior-floor-finish', [0, -.005, 5], [mesh(dark)], [2.4, .02, 9]),
        entity('exterior-gallery', [0, 2, -7], [mesh([.94, .92, .86, 1], {metallic: 0, roughness: .64})], [12, 4, .4]),
        entity('route-stop', [0, .6, -2.4], [box('route-stop-shape', [2.5, .6, .06])]),
        animated,
    );
    await Promise.all([writeFile(manifest, JSON.stringify(project)), writeFile(path, JSON.stringify(scene))]);
    return {manifest, animation: animated.components.find(value => value.data.kind === 'animation').data.settings};
}

async function installRibbon(assets) {
    const game = name => new URL(`../game/assets/${name}`, import.meta.url);
    const [room, registered, catalog, bytes] = await Promise.all([
        readJson(game('scenes/animation-room.json')), readJson(game('asset-catalog.json')),
        readJson(join(assets, 'asset-catalog.json')), readFile(game(ribbonAsset)),
    ]);
    const source = room.entities.find(entity => entity.key === 'clip-demo');
    const entry = registered.assets.find(asset => asset.path === ribbonAsset);
    assert.ok(source && entry);
    assert.equal(digest(bytes), entry.fingerprint);
    catalog.assets.push(entry);
    await mkdir(join(assets, 'characters'));
    await Promise.all([
        writeFile(join(assets, ribbonAsset), bytes),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify(catalog)),
    ]);
    return entity(ribbon, [-.54, 1.85, -4.5], source.components, [.55, .55, .55]);
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function mesh(color, pbr) {
    return component('mesh', {kind: 'mesh_renderer', model_path: 'models/cube.glb',
        material: {base_color_factor: color, ...(pbr ? {pbr} : {})}});
}

function box(id, halfExtents) {
    return component(id, {kind: 'collider', collider: {kind: 'box', half_extents: halfExtents, offset: [0, 0, 0]}});
}

function assertEnvironment(scene) {
    assert.equal(scene.lighting.exposure.mode, 'adaptive');
    assert.equal(scene.lighting.local_shadow_light, 'porch-lantern');
    assert.equal(scene.volumetric_fog.quality, 'low');
    assert.equal(scene.acoustics.zones[0].id, roomZone);
}

async function runPlayer(installation, evidence) {
    const image = await realpath(join(installation, 'game.exe'));
    assert.deepEqual(await readFile(image), await readFile(join(packageDirectory, 'release/player/game.exe')));
    const frames = join(evidence, 'player-frames');
    const cwd = join(evidence, 'independent-player');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const tracePath = join(evidence, 'player-living-route.json');
    const child = spawn(image, ['--record-playtest', tracePath], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...paths, ...captureEnvironment(frames)}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('close', code => resolve({code}));
    });
    try {
        const indoor = await sampleFrame(frames, -1, evidence, 'player-indoor');
        await waitFor(async () => {
            try { return await pointer(child.pid, image, 'player-route-focus'); }
            catch (error) { if (!String(error.message).includes('foreground')) throw error; return null; }
        }, 'Player foreground');
        let outside, settled, ribbonMotion;
        await pointer(child.pid, image, 'player-route-down');
        try {
            await delay(3350);
            outside = await sampleFrame(frames, indoor.frame, evidence, 'player-exterior');
            await delay(550);
            settled = await sampleFrame(frames, outside.frame, evidence, 'player-exterior-settled');
            // The authored stop keeps the follow camera fixed even if the
            // capture layer delays the physical walk to the outdoor gallery.
            ribbonMotion = await captureRibbonMotion(frames, settled, evidence, 'player');
        } finally {
            await pointer(child.pid, image, 'player-route-up');
        }
        assertContrast(indoor, settled, 'Standalone Player');
        const cues = await waitFor(() => readCues(paths.ENGINE_LOG_DIR, child.pid), 'independent Player weather cues', 45_000);
        await pointer(child.pid, image, 'player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(12000, {timeout: true}, {ref: false})]), {code: 0});
        const trace = await readJson(tracePath);
        assert.equal(trace.schema_version, 1);
        const positions = trace.records.filter(record => record.type === 'position' && record.actor === walker);
        assert.ok(positions.some(record => record.position[2] > 7), 'The walk started in the room');
        assert.ok(positions.some(record => record.position[2] < exitZ), 'Player crossed the authored room exit');
        const audio = await waitFor(() => readClosedAudio(paths.ENGINE_LOG_DIR, child.pid), 'Player retired native audio output');
        return {indoor, outside, settled, ribbonMotion, cues, audio, finalPosition: positions.at(-1).position, tracePath};
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1000, undefined, {ref: false})]);
    }
}

function captureEnvironment(frames) {
    return {VK_LAYER_PATH: layer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot', VK_SCREENSHOT_DIR: frames,
        VK_SCREENSHOT_FRAMES: '0-500-5', ENGINE_LOG_MODE: 'debug'};
}

async function frameIndices(frames) {
    return (await readdir(frames)).filter(file => /^\d+\.ppm$/.test(file)).map(file => Number.parseInt(file, 10));
}

async function sampleFrame(frames, after, evidence, label, surface) {
    return waitFor(async () => {
        for (const frame of (await frameIndices(frames)).filter(index => index > after).sort((a, b) => b - a)) {
            const image = await readCompleteFrame(frames, frame, surface);
            if (!image) continue;
            const {bytes, width, height, pixelStart} = image;
            const patches = [.24, .76].map(x => {
                let total = 0;
                for (let y = -8; y <= 8; y++) for (let dx = -8; dx <= 8; dx++) {
                    const offset = pixelStart + ((Math.round(height * .42) + y) * width + Math.round(width * x) + dx) * 3;
                    total += .2126 * bytes[offset] + .7152 * bytes[offset + 1] + .0722 * bytes[offset + 2];
                }
                return total / 289;
            });
            await writeFile(join(evidence, `${label}.ppm`), bytes);
            return {frame, width, height, patches};
        }
        return null;
    }, `new complete Vulkan frame for ${label}`);
}

async function readCompleteFrame(frames, index, surface) {
    const bytes = await readFile(join(frames, `${index}.ppm`));
    const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 120));
    if (!header) return null;
    const width = Number(header[1]), height = Number(header[2]), pixelStart = header[0].length;
    if ((surface && (width !== surface.width || height !== surface.height)) || bytes.length !== pixelStart + width * height * 3) return null;
    return {bytes, width, height, pixelStart};
}

async function captureRibbonMotion(frames, settled, evidence, host) {
    const sampled = new Set();
    const observations = [];
    return waitFor(async () => {
        const indices = (await frameIndices(frames)).filter(index => index >= settled.frame && !sampled.has(index)).sort((a, b) => a - b);
        for (const frame of indices) {
            const image = await readCompleteFrame(frames, frame, settled);
            if (!image) continue;
            sampled.add(frame);
            const {base, tip} = ribbonCentroids(image);
            const minimumPixels = image.width * image.height * .00012;
            if (base.count < minimumPixels || tip.count < minimumPixels) continue;
            const sample = {frame, base, tip};
            // The traveler may still settle in the first frame. Compare phases with each other.
            const match = observations.find(previous => Math.abs(tip.x - previous.tip.x) >= .018 &&
                Math.hypot(base.x - previous.base.x, base.y - previous.base.y) <= .004 &&
                Math.abs(base.count - previous.base.count) <= Math.min(base.count, previous.base.count) * .2);
            observations.push(sample);
            if (!match) continue;
            const [left, right] = [match, sample].sort((a, b) => a.tip.x - b.tip.x);
            await Promise.all([left, right].map((phase, index) => copyFile(join(frames, `${phase.frame}.ppm`),
                join(evidence, `${host}-ribbon-${index === 0 ? 'left' : 'right'}.ppm`))));
            return {left, right, horizontalTipDelta: right.tip.x - left.tip.x,
                horizontalBaseDelta: Math.abs(right.base.x - left.base.x)};
        }
        return null;
    }, `${host} moved the ribbon tip while the blue base stayed still`);
}

function ribbonCentroids({bytes, width, height, pixelStart}) {
    const base = {x: 0, y: 0, count: 0}, tip = {x: 0, y: 0, count: 0};
    for (let y = Math.floor(height * .1); y < height * .61; y++) {
        for (let x = Math.floor(width * .18); x < width * .54; x++) {
            const offset = pixelStart + (y * width + x) * 3;
            const red = bytes[offset], green = bytes[offset + 1], blue = bytes[offset + 2];
            const region = green - Math.max(red, blue) >= 17 ? tip : blue - Math.max(red, green) >= 17 ? base : null;
            if (!region) continue;
            region.x += x;
            region.y += y;
            region.count++;
        }
    }
    for (const region of [base, tip]) {
        if (!region.count) continue;
        region.x /= region.count * width;
        region.y /= region.count * height;
    }
    return {base, tip};
}

function assertContrast(indoor, outdoor, host) {
    assert.ok(outdoor.frame > indoor.frame && outdoor.patches.every((value, index) => value > indoor.patches[index] + 15),
        `${host} showed the bright gallery after exiting the dark walkway: ${JSON.stringify({indoor, outdoor})}`);
}

async function readLogs(logs, pid) {
    const records = [];
    for (const {name} of (await readdir(logs, {withFileTypes: true})).filter(entry => entry.isDirectory() && entry.name.includes(`-${pid}-`))) {
        const session = join(logs, name);
        for (const file of (await readdir(session)).filter(value => /^\d+\.jsonl$/.test(value)).sort()) {
            const bytes = await readFile(join(session, file), 'utf8');
            records.push(...bytes.split('\n').slice(0, -1).filter(Boolean).map(JSON.parse));
        }
    }
    return records.filter(record => record.process_id === pid);
}

async function readCues(logs, pid) {
    const cues = (await readLogs(logs, pid)).filter(record => record.component === 'environment::cue').flatMap(({message}) => {
        const match = /^Committed environment cue: scene=([\w-]+), run=[\w-]+, generation=\d+, tick=(\d+), phase=(\d+), slot=([\w-]+), sequence=[\w-]+, status=(\w+)$/.exec(message);
        if (!match || match[1] !== sceneId) return [];
        return [[Number(match[2]), Number(match[3]), match[4], match[5]]];
    }).slice(0, 2);
    if (cues.length < 2) return null;
    assert.deepEqual(cues, [[rainTick, rainTick, 'rain', 'Started'], [clearTick, clearTick, 'clear', 'Started']]);
    return cues;
}

async function readClosedAudio(logs, pid) {
    for (const {message} of (await readLogs(logs, pid)).filter(record => record.component === 'audio::scene')) {
        assert.doesNotMatch(message, /Scene audio output (?:stopped|could not close cleanly)/);
        const closed = /Scene audio output closed: submitted_blocks=(\d+), completed_blocks=(\d+), underruns=(\d+), peak_refill_ns=(\d+)/.exec(message);
        if (closed) {
            const [submitted, completed, underruns, peakRefillNs] = closed.slice(1).map(Number);
            assert.ok(completed >= 16 && submitted >= completed && peakRefillNs > 0);
            return {submitted, completed, underruns, peakRefillNs};
        }
    }
    return null;
}

async function pointer(pid, image, action, ...numbers) {
    const {stdout} = await exec(python, ['-B', nativePointer, String(pid), image, action, ...numbers.map(String)], {timeout: 7000, windowsHide: true});
    const result = JSON.parse(stdout);
    assert.equal(result.pid, pid);
    return result;
}

async function waitFor(probe, label, timeout = 18_000) {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
        const result = await probe();
        if (result) return result;
        await delay(60);
    }
    throw new Error(`Did not observe ${label}`);
}

async function readJson(path) { return JSON.parse(await readFile(path, 'utf8')); }
