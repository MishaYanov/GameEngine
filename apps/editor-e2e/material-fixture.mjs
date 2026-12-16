import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {readFile, readdir} from 'node:fs/promises';
import {setTimeout as delay} from 'node:timers/promises';
import {join} from 'node:path';
import {deflateSync} from 'node:zlib';

const screenshotLayer = process.env.GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH;
export const camera = {position: [0, 3, 12], yaw: 0, pitch: 0, vertical_fov: .85, near: .1, far: 85};

// The test plates share ordinary model-local positions, normals and color UVs.
export function plate(material, texture, repeats = 1) {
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

export function rgbaPng(width, height, sample) {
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

export function hash(bytes) {
    return createHash('sha256').update(bytes).digest('hex');
}

export function captureEnvironment(frames) {
    return {VK_LAYER_PATH: screenshotLayer, VK_INSTANCE_LAYERS: 'VK_LAYER_LUNARG_screenshot',
        VK_SCREENSHOT_DIR: frames, VK_SCREENSHOT_FRAMES: '0-105'};
}

export async function capture(directory, after, accept = () => true) {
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

export function readProbe({width, height, pixels}, [x, y, z], halfWidth) {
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
