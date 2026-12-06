import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {copyFile, mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {createInterface} from 'node:readline';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';

const nativeInput = fileURLToPath(new URL('./native-pointer.py', import.meta.url));
const bridgeMesh = new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url);
const exec = promisify(execFile);
const worldId = 'terrain-route';
const regionId = 'distant-cell';
const terrainId = 'a3cc4f99-bb5c-463c-9b0d-3e60544fb000';
const sampleCount = 9;
const spacing = .5;
const bodyHalfHeight = .9;
const bridgeTop = .5;

export async function writeTerrainTraversalFixture(root) {
    const assets = join(root, 'assets');
    await Promise.all(['models', 'scenes'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const tiles = [
        {id: 'a3cc4f99-bb5c-463c-9b0d-3e60544fb001', rows: [2, 1.8, .5, .5, -1, -1, .5, .5, .5]},
        {id: 'a3cc4f99-bb5c-463c-9b0d-3e60544fb002', rows: [.5, .375, .25, .125, 0, 0, 0, 0, 0]},
    ];
    const records = await Promise.all(tiles.map(async (tile, index) => {
        const path = `terrain-${tile.id}.terrain-tile`;
        const bytes = tileBytes(index, tile.rows);
        await writeFile(join(assets, path), bytes);
        return {id: tile.id, path, kind: 'terrain_tile', revision: 1, bytes: bytes.length,
            fingerprint: createHash('sha256').update(bytes).digest('hex')};
    }));
    const floor = collider => component('body', {kind: 'collider', collider});
    const box = halfExtents => ({kind: 'box', half_extents: halfExtents, offset: [0, 0, 0]});
    const scene = {
        schema_version: 8, bindings: {}, lights: [],
        camera: {position: [0, 6, 9], pitch: -.7, yaw: 0, vertical_fov: .85, near: .1, far: 100},
        environment: {ambient_linear: [1, 1, 1], sky_exposure_ev: 0},
        entities: [
            ...tiles.map((tile, index) => entity(`ground-${index}`, [-2, 0, index * 4], [
                component('terrain', {kind: 'terrain_tile', settings: {
                    asset_id: tile.id, max_walkable_slope_degrees: 45, interaction: {},
                }}),
            ])),
            entity('bridge-deck', [0, .375, 2.25], [
                component('mesh', {kind: 'mesh_renderer', model_path: 'models/bridge.glb', mesh_index: 0}),
                floor(box([.5, .5, .5])),
            ], [2, .25, 1.8]),
            entity('walker', [0, bodyHalfHeight + .05, 7], [
                floor(box([.2, bodyHalfHeight, .2])),
                component('motor', {kind: 'character_controller', settings: {
                    walk_speed: 2, ground_acceleration: 30, air_acceleration: 8, gravity: 20,
                    max_fall_speed: 30, jump_speed: 7, ground_probe: .02, step_height: .15,
                    coyote_ticks: 5, jump_buffer_ticks: 5, jump_action: 'jump',
                }}),
                component('input', {kind: 'player_controller', settings: {
                    input: {kind: 'project_default'}, space: 'world', local: true,
                }}),
            ]),
        ],
    };
    const regionPath = `scenes/${regionId}.json`;
    const worldPath = `scenes/${worldId}.json`;
    const manifest = join(root, 'project.json');
    await Promise.all([
        copyFile(bridgeMesh, join(assets, 'models', 'bridge.glb')),
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: records})),
        writeFile(join(assets, worldPath), JSON.stringify(scene)),
        writeFile(join(assets, regionPath), JSON.stringify({...scene, entities: [entity('distant-marker', [1000, 0, 1000], [])]})),
        writeFile(manifest, JSON.stringify({
            schema_version: 3, name: 'Terrain Qualification Route', fixed_hz: 60, max_catchup_steps: 8,
            startup_scene_id: worldId, behaviors: [],
            input_profile: {schema_version: 1,
                movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
                actions: [{id: 'jump', key: 'space'}]},
            scenes: [{id: worldId, asset_path: worldPath}, {id: regionId, asset_path: regionPath}],
            // The existing Playtrace focus API is enabled for persistent worlds with a region.
            world_regions: [{world: worldId, scene: regionId, bounds: {min: [999, -2, 999], max: [1001, 3, 1001]},
                preload_distance: 2, release_distance: 4}],
        })),
    ]);
    return manifest;
}

function component(id, data) {
    return {id, schema_version: 1, enabled: true, data};
}

function entity(key, position, components, scale = [1, 1, 1]) {
    return {key, name: key, active: true, components, transform: {position, rotation: [0, 0, 0], scale}};
}

function tileBytes(gridZ, heights) {
    const samples = sampleCount ** 2;
    const cells = (sampleCount - 1) ** 2;
    const bytes = Buffer.alloc(67 + samples * 8 + cells);
    bytes.write('GETT', 0, 'ascii');
    bytes.writeUInt16LE(1, 4);
    bytes.write(terrainId, 6, 'ascii');
    bytes.writeInt32LE(gridZ, 46);
    bytes.writeUInt32LE(sampleCount, 50);
    bytes.writeUInt32LE(sampleCount, 54);
    bytes.writeFloatLE(spacing, 58);
    bytes.writeFloatLE(spacing, 62);
    for (const [row, height] of heights.entries()) {
        for (let column = 0; column < sampleCount; column++) {
            const sample = row * sampleCount + column;
            bytes.writeFloatLE(height, 67 + sample * 4);
            bytes[67 + samples * 4 + cells + sample * 4] = 255;
        }
    }
    return bytes;
}

export async function traverseInstalledTerrain(installation, evidence, {
    environment = {}, beforeMove, independentWorkingDirectory = false,
    reachedSlope = focus => focus.position[2] < 1.45, checkRoute = verifyRoute,
} = {}) {
    const image = join(installation, 'game.exe');
    const tracePath = join(evidence, 'terrain-player-playtrace.json');
    const appPaths = Object.fromEntries(['APPDATA', 'LOCALAPPDATA', 'TEMP', 'TMP', 'ENGINE_LOG_DIR']
        .map(key => [key, join(evidence, 'route-player-' + key.toLowerCase())]));
    await Promise.all(Object.values(appPaths).map(path => mkdir(path)));
    const child = spawn(image, ['--record-playtrace', tracePath], {
        cwd: independentWorkingDirectory ? appPaths.TEMP : installation, windowsHide: true, stdio: ['ignore', 'ignore', 'pipe'],
        env: {...process.env, ...appPaths, ...environment, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1'},
    });
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('exit', code => resolve({code}));
    });
    const log = createInterface({input: child.stderr});
    const observations = [];
    const diagnostics = [];
    log.on('line', line => {
        const match = /^\[Debug\] \[world_route_replay\] (\{.*\}) \(.*\)$/.exec(line);
        if (match) observations.push(JSON.parse(match[1]));
        diagnostics.push(line);
        if (diagnostics.length > 100) diagnostics.shift();
    });
    const until = async (description, ready, timeout = 25_000) => {
        const deadline = performance.now() + timeout;
        while (performance.now() < deadline) {
            if (child.exitCode !== null || child.pid === undefined) break;
            const observation = await ready(observations.at(-1));
            if (observation) return observation;
            await delay(60);
        }
        throw new Error('Did not reach ' + description);
    };
    const input = async action => {
        const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
            '-B', nativeInput, String(child.pid), image, action,
        ], {timeout: 5000, windowsHide: true});
        assert.equal(JSON.parse(stdout).pid, child.pid);
    };
    try {
        await until('the initial terrain route observation', sample => sample);
        await until('the disposable Player in the foreground', async () => {
            try {
                await input('player-route-focus');
                return true;
            } catch (error) {
                if (!String(error.message).includes('in the foreground')) throw error;
                return false;
            }
        });
        // The standalone Player advances its fixed-step clock only while focused.
        await until('initial fixed-step terrain telemetry', sample => sample?.focus.grounded);
        const presentation = await beforeMove?.();
        const started = observations.at(-1);
        const from = observations.length - 1;
        await input('player-route-down');
        let stopped;
        try {
            const approached = await until('the steep uphill face beyond the bridge', sample =>
                reachedSlope(sample.focus) && sample);
            stopped = await until('one second of attempted uphill walking', sample =>
                sample.focus.tick >= approached.focus.tick + 60 && sample);
        } finally {
            await input('player-route-up');
        }
        const routed = observations.slice(from);
        checkRoute(started, stopped, routed);
        await input('player-route-close');
        assert.deepEqual(await Promise.race([exited, delay(8000, {timeout: true})]), {code: 0});
        const trace = JSON.parse(await readFile(tracePath, 'utf8'));
        const presses = trace.actions.filter(action => action.type === 'keyboard_input')
            .map(action => action.keys.includes('KeyW'));
        assert.ok(presses.includes(true) && presses.lastIndexOf(false) > presses.indexOf(true), 'The installed Player recorded the actual W press and release');
        return {observations: routed, stopped: stopped.focus, ...(presentation ? {presentation} : {})};
    } finally {
        log.close();
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1500)]);
        await writeFile(join(evidence, 'terrain-route-player.log'), diagnostics.join('\n'));
    }
}

function verifyRoute(started, stopped, observations) {
    assert.ok(started.focus.position[2] > 6);
    assert.ok(observations.some(({focus}) => focus.position[2] < 3.9 && focus.grounded), 'Cross the terrain seam on foot');
    assert.ok(observations.some(({focus}) => focus.position[2] > 1.8 && focus.position[2] < 2.45 && focus.grounded &&
        Math.abs(focus.position[1] - (bridgeTop + bodyHalfHeight)) < .065), 'The bridge collider keeps the player above the trench');
    assert.ok(stopped.focus.grounded && stopped.focus.position[2] > .8 && stopped.focus.position[2] < 1.45,
        'The steep slope stops the character on safe ground');
    assert.ok(observations.every(({focus, run_id, scene_id, scene_generation}) => focus.position.every(Number.isFinite) &&
        focus.position[1] >= bodyHalfHeight - .02 && run_id === started.run_id && scene_id === worldId &&
        scene_generation === started.scene_generation), 'The character stays above the trench in the same Player run');
}
