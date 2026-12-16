import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {addEnvironmentHold} from './runtime-material-fixture.mjs';
import {hash, readProbe} from './material-fixture.mjs';

export async function addLocalEffects(root) {
    const assets = join(root, 'assets');
    await mkdir(join(assets, 'materials'));
    const scenePath = join(assets, 'scenes/materials.json');
    const scene = JSON.parse(await readFile(scenePath, 'utf8'));
    const records = [];
    for (const [key, parameters] of [
        ['target', {saturation_mask: {type: 'float', value: 1}}],
        ['control', {saturation_sphere: {type: 'vector3', value: [.65, .15, 1]}}],
    ]) {
        const id = '20000000-0000-4000-8000-00000000000' + (records.length + 1);
        const path = 'materials/' + key + '.material.json';
        const bytes = Buffer.from(JSON.stringify({schema_version: 1, parameters}));
        await writeFile(join(assets, path), bytes);
        records.push({id, path, kind: 'material', revision: 1, fingerprint: hash(bytes), bytes: bytes.length});
        const owner = scene.entities.find(entity => entity.key === key);
        const material = owner.components[0].data.material;
        delete material.saturation;
        material.binding = {asset_id: id};
    }
    await writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: records}));
    await writeFile(scenePath, JSON.stringify(scene));
    await addEnvironmentHold(root);
}

/** The world is gray. The left plate retains all colors, the right only its center. */
export function masked(frame) {
    const sample = (x, y) => readProbe(frame, [x, y, 1], 3).mean;
    const gray = color => Math.max(...color) - Math.min(...color) <= 4;
    const left = sample(-2.5, 4.2);
    const center = sample(1.6, 4.2);
    return left[0] > left[1] + 45 && center[1] > center[0] + 40 &&
        gray(sample(.7, 4.2)) && gray(sample(2.5, 4.2)) && gray(sample(1.6, 1.8));
}
