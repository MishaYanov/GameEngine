import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {mkdir, mkdtemp, readFile, readdir, realpath, rename, writeFile} from 'node:fs/promises';
import {isAbsolute, join, relative} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';
import {ambienceId, ambiencePath, clearingSubtitle, digest, hudAnchor, profileId, projectName, rainSubtitle,
    rainyPhase, sceneId, secondSceneId, writeEnvironmentAcousticsFixture} from './environment-acoustics-fixture.mjs';

const outputRoot = process.env.GAME_ENGINE_EDITOR_E2E_ROOT;
const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
const configured = process.platform === 'win32' && packageDirectory && outputRoot && screenshotLayer;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
const acousticEditor = 'editor-scene-acoustics-editor';
const environmentPreview = 'editor-environment-preview';
const environmentProfiles = 'editor-environment-profiles';
const comparison = 'editor-game-acoustics-comparison button';
const nativePointer = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const exec = promisify(execFile);

test('Native environment phases and room acoustics survive authoring and independent Player export', {
    skip: configured ? false : 'Set the Windows Editor package, output directory and Vulkan screenshot layer',
    timeout: 180_000,
}, async () => {
    assert.ok(isAbsolute(outputRoot) && isAbsolute(screenshotLayer));
    await readFile(join(screenshotLayer, 'VkLayer_screenshot.json'));
    await mkdir(outputRoot, {recursive: true});
    const evidence = await mkdtemp(join(await realpath(outputRoot), 'environment-acoustics-'));
    const source = join(evidence, 'source');
    const manifest = await writeEnvironmentAcousticsFixture(source);
    const frames = join(evidence, 'editor-frames');
    const destination = join(evidence, 'export');
    await Promise.all([mkdir(frames), mkdir(destination)]);
    const report = {editor: {}, audio: {capture: 'WinMM output lifecycle and live bypass acknowledgment. PCM loopback was not measured.'}};
    let installation;

    await withEditor('environment-acoustics-authoring', async ({view, root, pid}) => {
        await openWorkspace(view, manifest);
        await view.resize(1480, 880);
        await view.waitFor(`!!document.querySelector('${environmentPreview} summary')`, 'environment preview control');
        const before = await view.invoke('editor_snapshot');
        assert.equal(before.project.environment.profiles[0].id, profileId);
        assert.equal(before.project.environment.profiles[0].members.length, 2);
        await view.click(`${environmentPreview} summary`, {label: 'Environment Preview'});
        const beforePreview = await latestIndex(frames);
        await fillLabel(view, environmentPreview, 'Preview phase (ticks)', rainyPhase);
        await view.click(`${environmentPreview} button`, {label: 'Preview Environment'});
        await view.waitFor(`document.querySelector('${environmentPreview}')?.innerText.includes('Preview paused at tick ${rainyPhase}')`, 'paused environment preview');
        report.editor.preview = await capture(frames, beforePreview, 'rain', evidence, 'editor-preview');
        const previewed = await view.invoke('editor_snapshot');
        assert.equal(previewed.revision, before.revision);
        assert.deepEqual(previewed.document.environment, before.document.environment);
        assert.deepEqual(previewed.project.environment, before.project.environment);
        const beforeRestore = await latestIndex(frames);
        await view.click(`${environmentPreview} button`, {label: 'Restore Authored Environment'});
        report.editor.restored = await capture(frames, beforeRestore, 'authored', evidence, 'editor-restored');
        assert.equal((await view.invoke('editor_snapshot')).revision, before.revision);

        await authorRoom(view);
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => !s.document.environment.acoustics)', 'Undo clears the authored room zone');
        await view.click('workspace-toolbar button', {label: 'Redo'});
        await view.waitFor(snapshot + '.then(s => s.document.environment.acoustics?.zones[0]?.id === "covered-walkway")', 'Redo restores the zone');
        await authorDuration(view);
        await view.click('workspace-toolbar button', {label: 'Save All'});
        const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && !s.project_dirty && s)', 'saved room and environment library');
        await view.waitFor('/files? saved/.test(document.querySelector("workspace-toolbar .save-summary")?.textContent ?? "")', 'save acknowledgement');
        const disk = await readJson(join(source, `assets/scenes/${sceneId}.json`));
        assert.deepEqual(disk.environment.acoustics, saved.document.environment.acoustics);
        assert.deepEqual((await readJson(manifest)).environment, saved.project.environment);
        assert.equal(saved.project.environment.profiles[0].duration_ticks, 365);
        await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: saved.revision, discardUnsaved: false});
        await view.evaluate('location.reload(); true');
        await view.waitFor('!!document.querySelector("workspace-toolbar")', 'reloaded Editor workspace');
        const reopened = await view.waitFor(snapshot + '.then(s => !s.dirty && s.document.environment.acoustics?.zones.length === 1 && s)', 'reopened room and profile');
        assert.deepEqual(reopened.project.environment, saved.project.environment);
        assert.deepEqual(reopened.document.environment.acoustics, saved.document.environment.acoustics);
        const start = await latestIndex(frames);
        await view.click('workspace-toolbar button', {label: 'Play'});
        const game = await view.waitFor(viewport + '.then(s => s.settings.view === "game" && s.game_status?.run_id && s)', 'native Game viewport');
        const revisionInPlay = (await view.invoke('editor_snapshot')).revision;
        const runStarted = performance.now();
        const cues = observeCues(view, game.game_status.run_id, runStarted);
        await view.click(comparison, {label: 'Bypass Acoustics'});
        await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(game.game_status.run_id)} && s.settings.acoustics_bypass === true)`, 'dry comparison enabled');
        await view.click(comparison, {label: 'Bypass Acoustics'});
        await view.waitFor(viewport + '.then(s => !s.settings.acoustics_bypass)', 'live acoustics restored');
        assert.equal((await view.invoke('editor_snapshot')).revision, revisionInPlay, 'Comparing playback preserves the authored revision');
        const [dawn, rain, playedCues] = await Promise.all([
            capture(frames, start, 'dawn', evidence, 'editor-play-dawn', true),
            capture(frames, start, 'rain', evidence, 'editor-play-rain', true),
            cues,
        ]);
        report.editor.dawn = dawn;
        report.editor.rain = rain;
        report.editor.cues = playedCues;
        assert.deepEqual(playedCues.map(cue => cue.instance), [`rain-${sceneId}`, `clear-${sceneId}`]);
        assert.ok(playedCues[1].relativeMs > playedCues[0].relativeMs, 'Runtime UI publishes rain before clearing');
        assert.ok(dawn.frame < rain.frame, 'The profile advances from dawn to rain during idle Editor Play');
        report.editor.committedCues = await waitFor(() => committedCues(join(root, 'logs'), pid, game.game_status.run_id), 'Editor logged both committed cues');
        await view.click('workspace-toolbar button', {label: 'Stop'});
        const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && s)', 'Editor Play stopped');
        assert.deepEqual(stopped.document.environment, reopened.document.environment);
        report.audio.editor = await waitFor(() => closedAudio(join(root, 'logs'), pid), 'Editor retired the scene audio output');
        const build = await view.invoke('editor_prepare_project_build', {expectedRevision: stopped.revision, destination});
        installation = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    }, {openSample: false, environment: captureEnvironment(frames, '0-180')});

    const exported = join(installation.path, 'assets');
    const project = await readJson(join(installation.path, 'project.json'));
    assert.ok(project.environment.profiles[0].members.some(member => member.scene_id === secondSceneId));
    assert.deepEqual(project.environment, (await readJson(manifest)).environment);
    const catalog = await readJson(join(exported, 'asset-catalog.json'));
    const exportedAmbience = catalog.assets.find(asset => asset.id === ambienceId);
    assert.ok(exportedAmbience && exportedAmbience.kind === 'audio_clip');
    assert.equal(digest(await readFile(join(exported, ambiencePath))), exportedAmbience.fingerprint);
    assert.equal((await readJson(join(exported, `scenes/${sceneId}.json`))).environment.acoustics?.zones[0]?.id, 'covered-walkway');
    const original = await realpath(source);
    assert.equal(relative(evidence, original), 'source');
    await rename(original, join(evidence, 'source-unavailable'));

    const player = await installedPlayer(installation.path, evidence);
    report.player = {dawn: player.dawn, rain: player.rain, trace: player.trace, committedCues: player.committedCues};
    report.audio.player = player.audio;
    report.audio.playerWithoutScreenshotLayer = await installedAudioWithoutCapture(installation.path, evidence);
    const phaseSequence = cues => cues.map(({phase, tick, slot, sequence, status}) => ({phase, tick, slot, sequence, status}));
    assert.deepEqual(phaseSequence(report.editor.committedCues), phaseSequence(player.committedCues));
    for (const phase of ['dawn', 'rain']) {
        const difference = report.editor[phase].sky.map((channel, axis) => Math.abs(channel - player[phase].sky[axis]));
        assert.ok(Math.max(...difference) < 40, `Editor Play and independent Player have matching ${phase} sky: ${difference}`);
    }
    await writeFile(join(evidence, 'environment-acoustics-report.json'), JSON.stringify(report, null, 2) + '\n');
    console.log(`Environment and acoustics qualification evidence: ${evidence}`);
});

async function installedAudioWithoutCapture(installation, evidence) {
    const executable = join(installation, 'game.exe');
    const cwd = join(evidence, 'independent-audio');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all(Object.values(paths).map(path => mkdir(path, {recursive: true})));
    const child = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore', env: {
        ...process.env, ...paths, VK_INSTANCE_LAYERS: '', VK_SCREENSHOT_FRAMES: '', ENGINE_LOG_MODE: 'debug',
    }});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('exit', code => resolve({code}));
    });
    try {
        await playerWindow(child, executable, 'player-route-focus');
        await waitFor(() => committedCues(paths.ENGINE_LOG_DIR, child.pid), 'both ambient cues without screenshot capture');
        await playerWindow(child, executable, 'player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(16000, {timeout: true}, {ref: false})]), {code: 0});
        return await waitFor(() => closedAudio(paths.ENGINE_LOG_DIR, child.pid), 'uninstrumented scene audio retirement');
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1000)]);
    }
}

async function openWorkspace(view, manifest) {
    await view.invoke('editor_open_project', {manifestPath: manifest, expectedRevision: null, discardUnsaved: false});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor(`document.querySelector('editor-workspace') && document.body.innerText.includes(${JSON.stringify(projectName)})`, 'courtyard workspace');
}

async function authorRoom(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.click(`dialog[open] ${acousticEditor} button`, {label: 'Add Zone'});
    for (const [label, value] of [['Zone ID', 'covered-walkway'], ['Min Z', 4], ['Max Z', 8], ['Priority', 3],
        ['Reverb gain', .65], ['Decay (s)', 1.5]]) await fillLabel(view, acousticEditor, label, value);
    await view.click(`dialog[open] ${acousticEditor} button`, {label: 'Apply Zone'});
    await view.waitFor(snapshot + '.then(s => s.document.environment.acoustics?.zones[0]?.id === "covered-walkway")', 'applied native acoustic zone');
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
}

async function authorDuration(view) {
    await view.click('button[popovertarget="editor-game-menu"]');
    await view.click('#editor-game-menu button', {label: 'Scene Information…'});
    await view.click(`dialog[open] ${environmentProfiles} > details > summary`, {label: 'Environment Profiles'});
    await fillLabel(view, environmentProfiles, 'Cycle duration (ticks)', 365);
    await view.click(`dialog[open] ${environmentProfiles} button`, {label: 'Apply Environment Profile'});
    await view.waitFor(snapshot + '.then(s => s.project.environment.profiles[0].duration_ticks === 365)', 'applied native profile duration');
    await view.click('dialog[open] button', {label: 'Close Scene Information'});
}

async function fillLabel(view, scope, label, value) {
    const field = `[...document.querySelectorAll('${scope} input')].find(input =>
        input.closest('label')?.firstChild?.textContent?.trim() === ${JSON.stringify(label)} && !input.matches(':disabled'))`;
    await view.waitFor(`!!(${field})`, label);
    await view.evaluate(`(${field}).dataset.qualificationField = ${JSON.stringify(label)}`);
    await view.fill(`${scope} input[data-qualification-field=${JSON.stringify(label)}]`, String(value));
}

async function observeCues(view, run, started) {
    const observed = [];
    for (const subtitle of [rainSubtitle, clearingSubtitle]) {
        const cue = await view.waitFor(viewport + `.then(s => s.game_status?.run_id === ${JSON.stringify(run)} &&
            s.game_status.sequence?.subtitle === ${JSON.stringify(subtitle)} && s.game_status.sequence)`, `committed subtitle: ${subtitle}`);
        observed.push({...cue, relativeMs: performance.now() - started});
    }
    return observed;
}

function captureEnvironment(frames, range = '0-120-3') {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot', VK_SCREENSHOT_DIR: frames,
        VK_SCREENSHOT_FRAMES: range, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1'};
}

async function installedPlayer(installation, evidence) {
    const executable = join(installation, 'game.exe');
    assert.equal(digest(await readFile(executable)), digest(await readFile(join(packageDirectory, 'release/player/game.exe'))));
    const cwd = join(evidence, 'independent-player');
    const frames = join(evidence, 'player-frames');
    const tracePath = join(evidence, 'player-environment-playtrace.json');
    const paths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all([mkdir(frames), ...Object.values(paths).map(path => mkdir(path, {recursive: true}))]);
    const child = spawn(executable, ['--record-playtrace', tracePath], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...paths, ...captureEnvironment(frames)}});
    const exited = new Promise(resolve => { child.once('error', error => resolve({error})); child.once('exit', code => resolve({code})); });
    try {
        const dawn = await capture(frames, -1, 'dawn', evidence, 'player-dawn', true, child);
        await playerWindow(child, executable, 'player-route-focus');
        const rain = await capture(frames, dawn.frame, 'rain', evidence, 'player-rain', true, child);
        const cues = await waitFor(() => committedCues(paths.ENGINE_LOG_DIR, child.pid), 'Player logged both committed cues');
        await playerWindow(child, executable, 'player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(16000, {timeout: true}, {ref: false})]), {code: 0});
        const audio = await waitFor(() => closedAudio(paths.ENGINE_LOG_DIR, child.pid), 'Player retired the scene audio output');
        const trace = await readJson(tracePath);
        const steps = trace.actions.filter(action => action.type === 'tick').reduce((ticks, action) => ticks + action.count, 0);
        assert.ok(steps >= 60, `The independent Player committed ${steps} steps before the rainy capture`);
        return {dawn, rain, audio, committedCues: cues, trace: tracePath};
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1000)]);
    }
}

async function playerWindow(child, executable, action) {
    const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', nativePointer, String(child.pid), executable, action], {timeout: 6500, windowsHide: true});
    assert.equal(JSON.parse(stdout).pid, child.pid);
}

async function readJson(path) { return JSON.parse(await readFile(path, 'utf8')); }

async function processLogs(root, pid) {
    const records = [];
    const sessions = (await readdir(root, {withFileTypes: true})).filter(entry => entry.isDirectory() && entry.name.includes(`-${pid}-`));
    for (const {name} of sessions) {
        for (const segment of (await readdir(join(root, name))).filter(name => /^\d+\.jsonl$/.test(name)).sort()) {
            const bytes = await readFile(join(root, name, segment), 'utf8');
            for (const line of bytes.split('\n').slice(0, -1).filter(Boolean)) {
                const record = JSON.parse(line);
                if (record.process_id === pid) records.push(record);
            }
        }
    }
    return records;
}

async function committedCues(root, pid, runId = null) {
    const cues = [];
    for (const event of (await processLogs(root, pid)).filter(record => record.component === 'environment::cue')) {
        const match = /^Committed environment cue: scene=([\w-]+), run=([\w-]+), generation=(\d+), tick=(\d+), phase=(\d+), slot=([\w-]+), sequence=([\w-]+), status=(\w+)$/.exec(event.message);
        if (!match || match[1] !== sceneId || (runId !== null && match[2] !== runId)) continue;
        const [, scene, run, generation, tick, phase, slot, sequence, status] = match;
        cues.push({scene, run, generation: Number(generation), tick: Number(tick), phase: Number(phase), slot, sequence, status});
    }
    if (cues.length < 2) return null;
    const firstCycle = cues.slice(0, 2);
    assert.deepEqual(firstCycle.map(cue => [cue.phase, cue.tick, cue.slot, cue.status]),
        [[108, 108, 'rain', 'Started'], [255, 255, 'clear', 'Started']]);
    return firstCycle;
}

async function closedAudio(root, pid) {
    for (const {message} of (await processLogs(root, pid)).filter(record => record.component === 'audio::scene')) {
        assert.doesNotMatch(message, /Scene audio output (?:stopped|could not close cleanly)/);
        const match = /Scene audio output closed: submitted_blocks=(\d+), completed_blocks=(\d+), underruns=(\d+), peak_refill_ns=(\d+)/.exec(message);
        if (!match || Number(match[2]) < 16) continue;
        const [submittedBlocks, completeBlocks, underruns, peakRefillNs] = match.slice(1).map(Number);
        assert.ok(submittedBlocks >= completeBlocks && peakRefillNs > 0);
        return {submittedBlocks, completeBlocks, underruns, peakRefillNs};
    }
    return null;
}

async function frameIndices(dir) {
    return (await readdir(dir)).filter(name => /^\d+\.ppm$/.test(name)).map(name => Number.parseInt(name, 10)).sort((a, b) => a - b);
}

async function latestIndex(dir) { return (await frameIndices(dir)).at(-1) ?? -1; }

async function capture(dir, after, phase, evidence, label, checkHud = false, process = null) {
    return waitFor(async () => {
        assert.ok(!process || process.exitCode === null, `Player exited while looking for ${label}`);
        for (const index of (await frameIndices(dir)).filter(index => index > after)) {
            const bytes = await readFile(join(dir, `${index}.ppm`));
            const header = /^P6\s+(\d+)\s+(\d+)\s+255\r?\n/.exec(bytes.toString('ascii', 0, 100));
            if (!header) continue;
            const [width, height] = header.slice(1).map(Number);
            const pixels = bytes.subarray(header[0].length);
            if (width < 220 || height < 160 || pixels.length !== width * height * 3) continue;
            const sky = pixel(pixels, width, height, .72, .19);
            const hudWidth = Math.min(width, height * 3);
            const control = pixel(pixels, width, height, ((width - hudWidth) / 2 + hudWidth * hudAnchor[0]) / width, hudAnchor[1]);
            if (!matchesSky(phase, sky) || checkHud && !(control[1] > control[0] + 35 && control[1] > control[2] + 35)) continue;
            const path = join(evidence, label + '.ppm');
            await writeFile(path, bytes);
            return {file: path, frame: index, width, height, sky, hud: control};
        }
        return null;
    }, `${label} ${phase} frame`);
}

function matchesSky(phase, [r, g, b]) {
    if (phase === 'dawn') return r > b + 40 && r > g + 25;
    if (phase === 'rain') return b > r + 55 && b > g + 22;
    return g > r + 30 && g > b + 28;
}

function pixel(bytes, width, height, x, y) {
    const mean = [0, 0, 0];
    const pixelX = Math.round(x * (width - 1));
    const pixelY = Math.round(y * (height - 1));
    for (let dy = -2; dy <= 2; dy++) {
        for (let dx = -2; dx <= 2; dx++) {
            const offset = ((pixelY + dy) * width + pixelX + dx) * 3;
            for (let c = 0; c < 3; c++) mean[c] += bytes[offset + c] / 25;
        }
    }
    return mean;
}

async function waitFor(probe, label, timeout = 15000) {
    const deadline = Date.now() + timeout;
    while (Date.now() < deadline) {
        const result = await probe();
        if (result) return result;
        await delay(50);
    }
    throw new Error(`Timed out waiting for ${label}`);
}
