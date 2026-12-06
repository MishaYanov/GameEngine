import {createHash} from 'node:crypto';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const ids = {
    wall: ['3e85e668-dfb6-417c-9cb7-0cb0d636e83a', '9bd9c12a-d482-4ba0-995c-1b16afba7ae0'],
    lantern: ['e3517ac6-17bd-436f-9077-a463326a33d7', '58dbe799-4e22-4802-a7c9-047a17b72ee5'],
    low: ['e8403f7d-3bef-46c3-9d9b-2b8b888aa416', 'acc00898-fab3-4901-bb02-0280709991ae'],
    hud: '0179fb12-0bbc-40f6-8227-2bc967d92e3a',
};

export const visibilitySceneId = 'visibility-court';
export const visibleLanternPosition = [2.35, 1.25, 0.8];
export const visibleHudAnchor = [.13, .12];
export const expectedHiddenLanterns = 48;
export const expectedBaseTriangles = 12 * 6 * 6;
export const expectedVariantTriangles = 12;

export async function writeMeshVisibilityFixture(root, includeVisibility = true) {
    const assets = join(root, 'assets');
    const manifest = join(root, 'project.json');
    const scene = join(assets, 'scenes', visibilitySceneId + '.json');
    await Promise.all(['models', 'scenes', 'ui'].map(directory => mkdir(join(assets, directory), {recursive: true})));
    const wall = {positions: [[-4.7, -3.3, 3.5], [4.7, -3.3, 3.5], [0, 3.1, 3.5]],
        normals: Array.from({length: 3}, () => [0, 0, 1]), indices: [0, 1, 2]};
    const catalog = [];
    for (const [role, geometry, color] of [
        ['wall', wall, [.26, .28, .24, 1]],
        ['lantern', box(6), [.04, .6, .88, 1]],
        ['low', box(1), [.04, .6, .88, 1]],
    ]) {
        const path = 'models/' + role + '.glb';
        const bytes = modelGlb(role, geometry, color);
        await writeFile(join(assets, path), bytes);
        catalog.push({id: ids[role][0], path, kind: 'model', revision: 1, bytes: bytes.length,
            fingerprint: hash(bytes), meshes: [{index: 0, name: role, primitives: 1,
                identity: {id: ids[role][1], geometry_sha256: geometryDigest(geometry), source_key: role}}]});
    }
    const hudPath = 'ui/visibility-control.ui.json';
    const hud = Buffer.from(JSON.stringify({schema_version: 1, reference_size: [1920, 1080], widgets: [{
        id: 'visibility-control', label: 'Visibility control swatch', kind: 'panel', anchor: visibleHudAnchor,
        pivot: [.5, .5], offset: [0, 0], size: [140, 84], color: [.035, .75, .11, 1],
    }]}));
    await writeFile(join(assets, hudPath), hud);
    catalog.push({id: ids.hud, path: hudPath, kind: 'ui_document', revision: 1, bytes: hud.length, fingerprint: hash(hud)});
    const entities = [
        entity('proof-wall', 'wall', [0, 0, 0], [1, 1, 1]),
        entity('visible-lantern', 'lantern', visibleLanternPosition, [1.3, 1.3, 1.3]),
        ...Array.from({length: expectedHiddenLanterns}, (_, index) => entity('hidden-' + index, 'lantern', [
            (index % 8 - 3.5) * .29, (Math.floor(index / 8) - 2.5) * .30 - .55, .3 + index % 3 * .12,
        ], [.43, .43, .43])),
    ];
    const camera = {position: [0, 0, 13], yaw: 0, pitch: 0, vertical_fov: .84, near: .1, far: 65,
        projection: {mode: 'orthographic', vertical_height: 8}};
    const light = {key: 'qualification-sun', name: 'Qualification sun', kind: 'directional',
        position: [0, 12, 3], direction: [.1, -.25, -1], color: [1, .98, .94], intensity: .75, range: 20};
    const visibility = {
        occluders: [meshReference('wall')],
        mesh_lods: [{base: meshReference('lantern'), variants: [{source: meshReference('low'), below_height_px: 230}]}],
    };
    await Promise.all([
        writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: catalog})),
        writeFile(scene, JSON.stringify({schema_version: 8, bindings: {}, camera,
            environment: {ambient_linear: [.25, .25, .25], sky_exposure_ev: 0},
            lights: [light], entities})),
        writeFile(manifest, JSON.stringify({schema_version: 3, name: 'Mesh Visibility Qualification', fixed_hz: 60,
            max_catchup_steps: 8, startup_scene_id: visibilitySceneId, behaviors: [],
            scenes: [{id: visibilitySceneId, asset_path: 'scenes/' + visibilitySceneId + '.json'}],
            game_hud: ids.hud, ...(includeVisibility ? {visibility} : {})})),
    ]);
    return {manifest, assets, scene, camera, visibility, catalog};
}

function meshReference(role) {
    const [model, mesh] = ids[role];
    return {model, mesh};
}

function entity(key, role, position, scale) {
    return {key, name: key, active: true, transform: {position, rotation: [0, 0, 0], scale},
        components: [{id: 'mesh', schema_version: 1, enabled: true, data: {
            kind: 'mesh_renderer', model_path: 'models/' + role + '.glb', mesh_index: 0,
            asset_id: ids[role][0], mesh_id: ids[role][1],
        }}]};
}

function box(divisions) {
    const positions = [], normals = [], indices = [];
    const directions = [
        [[1,0,0], [0,0,-1], [0,1,0]],
        [[-1,0,0], [0,0,1], [0,1,0]],
        [[0,1,0], [1,0,0], [0,0,-1]],
        [[0,-1,0], [1,0,0], [0,0,1]],
        [[0,0,1], [1,0,0], [0,1,0]],
        [[0,0,-1], [-1,0,0], [0,1,0]],
    ];
    const line = divisions + 1;
    for (const [normal, horizontal, vertical] of directions) {
        const start = positions.length;
        for (let y = 0; y <= divisions; y++) {
            for (let x = 0; x <= divisions; x++) {
                positions.push(normal.map((value, axis) => value * .5
                    + horizontal[axis] * (x / divisions - .5)
                    + vertical[axis] * (y / divisions - .5)));
                normals.push(normal);
            }
        }
        for (let y = 0; y < divisions; y++) {
            for (let x = 0; x < divisions; x++) {
                const a = start + y * line + x;
                indices.push(a, a + 1, a + line, a + line, a + 1, a + line + 1);
            }
        }
    }
    return {positions, normals, indices};
}

function geometryDigest({positions, normals, indices}) {
    const h = createHash('sha256');
    const little64 = value => {
        const output = Buffer.alloc(8);
        output.writeBigUInt64LE(BigInt(value));
        return output;
    };
    h.update('engine-mesh-geometry-v1');
    h.update(little64(1));
    h.update(little64(positions.length));
    h.update(floatBytes(positions.flatMap((coordinate, index) => [...coordinate, 0, 0, ...normals[index]])));
    h.update(little64(indices.length));
    h.update(indexBytes(indices));
    return h.digest('hex');
}

function modelGlb(name, {positions, normals, indices}, color) {
    const positionsBuffer = floatBytes(positions.flat());
    const normalsBuffer = floatBytes(normals.flat());
    const indicesBuffer = indexBytes(indices);
    const binary = Buffer.concat([positionsBuffer, normalsBuffer, indicesBuffer]);
    const min = [0, 1, 2].map(axis => Math.min(...positions.map(vertex => vertex[axis])));
    const max = [0, 1, 2].map(axis => Math.max(...positions.map(vertex => vertex[axis])));
    const document = {
        asset: {version: '2.0'}, scene: 0, scenes: [{nodes: [0]}], nodes: [{mesh: 0}],
        meshes: [{name, extras: {game_engine_mesh_id: name},
            primitives: [{attributes: {POSITION: 0, NORMAL: 1}, indices: 2, material: 0}]}],
        materials: [{doubleSided: true, pbrMetallicRoughness: {baseColorFactor: color, metallicFactor: 0, roughnessFactor: .8}}],
        buffers: [{byteLength: binary.length}],
        bufferViews: [
            {buffer: 0, byteOffset: 0, byteLength: positionsBuffer.length, target: 34962},
            {buffer: 0, byteOffset: positionsBuffer.length, byteLength: normalsBuffer.length, target: 34962},
            {buffer: 0, byteOffset: positionsBuffer.length + normalsBuffer.length, byteLength: indicesBuffer.length, target: 34963},
        ],
        accessors: [
            {bufferView: 0, componentType: 5126, count: positions.length, type: 'VEC3', min, max},
            {bufferView: 1, componentType: 5126, count: normals.length, type: 'VEC3'},
            {bufferView: 2, componentType: 5125, count: indices.length, type: 'SCALAR'},
        ],
    };
    const data = Buffer.from(JSON.stringify(document));
    const json = Buffer.concat([data, Buffer.alloc((4 - data.length % 4) % 4, 0x20)]);
    const header = Buffer.alloc(20);
    header.write('glTF', 0, 'ascii');
    header.writeUInt32LE(2, 4);
    header.writeUInt32LE(header.length + json.length + 8 + binary.length, 8);
    header.writeUInt32LE(json.length, 12);
    header.write('JSON', 16, 'ascii');
    const binHeader = Buffer.alloc(8);
    binHeader.writeUInt32LE(binary.length, 0);
    binHeader.writeUInt32LE(0x004e4942, 4);
    return Buffer.concat([header, json, binHeader, binary]);
}

function floatBytes(values) {
    const data = Buffer.alloc(values.length * 4);
    values.forEach((value, index) => data.writeFloatLE(value, index * 4));
    return data;
}

function indexBytes(values) {
    const data = Buffer.alloc(values.length * 4);
    values.forEach((value, index) => data.writeUInt32LE(value, index * 4));
    return data;
}

function hash(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}
