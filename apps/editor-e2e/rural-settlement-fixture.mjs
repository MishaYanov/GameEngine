import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {catalog, component, entity, world, writeFixture} from './biome-qualification-support.mjs';

export const name = 'Rural Settlement Qualification';
export const playerStart = [1, 1.025, 3.6];
export const bridgeTop = .5;
export const terrainIds = ['b2f51247-6321-49c2-adc1-a6438504a401', 'b2f51247-6321-49c2-adc1-a6438504a402'];
export const riverPoints = [[-3.4, -.375, -.5, 1.5, 2.25], [0, -.375, -.5, 1.5, 2.25], [5.4, -.375, -.5, 1.5, 2.25]];
export const pondPoints = [[-5.7, -1.26], [-3.75, -1.26], [-3.75, .26], [-5.7, .26]];
export const pondElevation = -.375;

const grass = texture('a3cc4f99-bb5c-463c-9b0d-3e60544faf01', 'textures/grass.png',
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGPwmG3yHwAEXQIXc45RLQAAAABJRU5ErkJggg==');
export const clay = texture('a3cc4f99-bb5c-463c-9b0d-3e60544faf02', 'textures/clay.png',
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGO46yfxHwAFkgJD8DEOJAAAAABJRU5ErkJggg==');
export const pattern = texture('a3cc4f99-bb5c-463c-9b0d-3e60544fc001', 'textures/water-pattern.png',
    'iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAYAAACp8Z5+AAAAI0lEQVR4nGPQ1dX9j4wZ7ty58x8ZM1RUVPxHxgxbtmz5j4wBHrcqbX88YhQAAAAASUVORK5CYII=');

export async function writeRuralSettlement(root) {
    const cube = await readFile(new URL('../editor-host/src-tauri/assets/primitives/cube.glb', import.meta.url));
    const modelPath = 'models/timber.glb';
    const mesh = () => component('mesh', {kind: 'mesh_renderer', model_path: modelPath, mesh_index: 0});
    const bridge = entity('timber-bridge', [1, bridgeTop - .125, -.5], [mesh(),
        component('floor', {kind: 'collider', collider: {kind: 'box', half_extents: [.5, .5, .5], offset: [0, 0, 0]}}),
    ], [1.6, .25, 3.3]);
    const cottages = [[-4.5, 1.05, 2.65], [4.6, 1.05, 2.55]].flatMap((position, index) => {
        const suffix = index + 1;
        return [entity(`storehouse-${suffix}`, position, [mesh()], [1.28, 1.7, .9]),
            entity(`roof-${suffix}`, [position[0], position[1] + .96, position[2]], [mesh()], [1.56, .23, 1.1])];
    });
    return writeFixture(root, {name, start: playerStart, layers: [grass, clay], extraAssets: [pattern, {path: modelPath, bytes: cube}],
        heightAt: (_x, row) => [3.5, .5, .5, -1, -1, .5, .33, .12, 0][row],
        manualPlantPosition: [-4.75, .5, -2.75], worldEntities: [bridge, ...cottages]});
}

export async function readVerifiedAsset(root, id, kind) {
    const entry = (await catalog(root)).find(asset => asset.id === id);
    assert.equal(entry?.kind, kind);
    const bytes = await readFile(join(root, entry.path));
    assert.equal(bytes.length, entry.bytes);
    assert.equal(digest(bytes), entry.fingerprint);
    return {entry, bytes};
}

export async function terrainSamples(root, records) {
    return Promise.all(records.map(async ({key, id}) => {
        const {entry, bytes} = await readVerifiedAsset(root, id, 'terrain_tile');
        assert.equal(bytes.toString('ascii', 0, 4), 'GETT');
        assert.equal(bytes.readUInt16LE(4), 1);
        assert.deepEqual(entry.dependencies, [grass.id, clay.id]);
        const columns = bytes.readUInt32LE(50), rows = bytes.readUInt32LE(54), count = columns * rows;
        assert.deepEqual([columns, rows, bytes[66]], [7, 9, 2]);
        assert.deepEqual([bytes.toString('ascii', 67, 103), bytes.toString('ascii', 103, 139)], [grass.id, clay.id]);
        const heightStart = 67 + bytes[66] * 36;
        const weightStart = heightStart + count * 4 + (columns - 1) * (rows - 1);
        assert.equal(bytes.length, weightStart + count * 4);
        const heights = Array.from({length: count}, (_, index) => bytes.readFloatLE(heightStart + index * 4));
        const weights = Array.from({length: count}, (_, index) => [...bytes.subarray(weightStart + index * 4, weightStart + (index + 1) * 4)]);
        for (const weight of weights) assert.equal(weight.reduce((total, value) => total + value, 0), 255);
        return {key, id, fingerprint: entry.fingerprint, columns, rows, heights, weights};
    }));
}

export function verifyTerrainSeam([west, east]) {
    for (let row = 0; row < west.rows; row++) {
        const left = row * west.columns + west.columns - 1;
        const right = row * east.columns;
        assert.equal(west.heights[left], east.heights[right]);
        assert.deepEqual(west.weights[left], east.weights[right]);
    }
}

export function verifyRuralRoute(start, stop, samples) {
    assert.ok(start.focus.grounded && start.focus.position[2] > 3.15, 'The actor starts grounded on the south approach');
    assert.equal(start.scene_id, world);
    assert.ok(samples.some(({focus}) => focus.position[2] > 1.45 && focus.position[2] < 2.4 && focus.grounded &&
        focus.position[1] > 1.13 && focus.position[1] < 1.4), 'The walkable approach climbs toward the bridge');
    assert.ok(samples.some(({focus}) => focus.position[2] > -1.6 && focus.position[2] < -.05 && focus.grounded &&
        Math.abs(focus.position[1] - (bridgeTop + .9)) < .065), 'The bridge holds the actor above the river bed');
    assert.ok(stop.focus.grounded && stop.focus.position[2] > -3.5 && stop.focus.position[2] < -2.75,
        'The actor stops safely at the non-walkable upper bank');
    assert.ok(samples.every(sample => sample.run_id === start.run_id && sample.scene_id === world &&
        sample.scene_generation === start.scene_generation && sample.focus.position.every(Number.isFinite) &&
        sample.focus.position[1] > .87 && Math.abs(sample.focus.position[0] - playerStart[0]) < .05),
    'The traversal keeps the same route and clears the trench');
}

export function digest(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

function texture(id, path, png) {
    return {id, path, bytes: Buffer.from(png, 'base64')};
}
