import assert from 'node:assert/strict';
import {copyFile, mkdtemp, readFile, realpath, rm, writeFile} from 'node:fs/promises';
import {dirname, join} from 'node:path';
import {northId, worldId, writeAnimatedRegionFixture} from './animated-region-fixture.mjs';
import {expectedBaseTriangles, expectedVariantTriangles, writeMeshVisibilityFixture} from './mesh-visibility-fixture.mjs';

export const expectedStreamedOcclusions = 12;
export const expectedStreamedTriangleSavings = (expectedStreamedOcclusions + 1) * expectedBaseTriangles - expectedVariantTriangles;
const wallPoint = [-3.12, 1.4, -13];
const wallScale = .38;

export async function writeStreamedVisibilityFixture(root) {
    const manifest = await writeAnimatedRegionFixture(root);
    const assets = join(root, 'assets');
    const scene = id => join(assets, 'scenes', `${id}.json`);
    const catalogPath = join(assets, 'asset-catalog.json');
    const [project, {camera}, north, catalog, reference] = await Promise.all([
        readJson(manifest), readJson(scene(worldId)), readJson(scene(northId)), readJson(catalogPath),
        copyVisibilityAssets(root, assets),
    ]);
    assert.equal(camera.yaw, 0, 'The north courtyard fixtures face the fixed, level-yaw Game camera');
    assert.ok(!camera.follow && !camera.projection, 'The comparison needs the fixed perspective lens');
    const wallOrigin = [wallPoint[0], wallPoint[1], wallPoint[2] - 3.5 * wallScale];
    const lanternPoint = pointOnRay(-2.25, 2.5, 14.7);
    north.entities.push(
        positionMesh(reference.wall, 'streamed-occlusion-wall', camera, wallOrigin, wallScale),
        positionMesh(reference.lantern, 'streamed-exposed-lantern', camera, lanternPoint, .58),
        ...Array.from({length: expectedStreamedOcclusions}, (_, index) => {
            const point = pointOnRay(wallPoint[0] + (index % 4 - 1.5) * .25,
                .7 + Math.floor(index / 4) * .21, 14.5 + index % 3 * .12);
            return positionMesh(reference.lantern, `streamed-hidden-lantern-${index}`, camera, point, .31);
        }),
    );
    project.visibility = reference.visibility;
    catalog.assets.push(...reference.catalog);
    await Promise.all([
        writeFile(manifest, JSON.stringify(project)),
        writeFile(scene(northId), JSON.stringify(north)),
        writeFile(catalogPath, JSON.stringify(catalog)),
    ]);
    return {manifest, visibility: reference.visibility};
}

function pointOnRay(x, y, depth) {
    const ratio = depth / -wallPoint[2];
    return [x * ratio, y * ratio, -depth];
}

function positionMesh(source, key, camera, [x, y, z], scale) {
    const sine = Math.sin(camera.pitch), cosine = Math.cos(camera.pitch);
    const [eyeX, eyeY, eyeZ] = camera.position;
    const position = [eyeX + x, eyeY + y * cosine - z * sine, eyeZ + y * sine + z * cosine];
    assert.ok(position[0] < -1, 'Visibility props stay off the traversal route');
    return {...source, key, name: key, transform: {position, rotation: [camera.pitch, 0, 0], scale: [scale, scale, scale]}};
}

async function copyVisibilityAssets(root, assets) {
    const parent = await realpath(root);
    const temporary = await mkdtemp(join(parent, '.visibility-reference-'));
    assert.equal(dirname(await realpath(temporary)), parent);
    try {
        const reference = await writeMeshVisibilityFixture(temporary);
        const scene = await readJson(reference.scene);
        const catalog = reference.catalog.filter(asset => asset.kind === 'model');
        await Promise.all(catalog.map(asset => copyFile(join(reference.assets, asset.path), join(assets, asset.path))));
        return {catalog, visibility: reference.visibility,
            wall: scene.entities.find(entity => entity.key === 'proof-wall'),
            lantern: scene.entities.find(entity => entity.key === 'visible-lantern')};
    } finally {
        await rm(temporary, {recursive: true});
    }
}

async function readJson(path) {
    return JSON.parse(await readFile(path, 'utf8'));
}
