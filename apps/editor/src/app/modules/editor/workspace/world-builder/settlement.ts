import {type AssetBucket, type Drawing, type WorldRecipe, entry, point, uid} from './world-builder.models';

type Style = 'cottage' | 'workshop' | 'village';

/** Keep the drawing ID so references survive a conversion. The original remains in draft Undo. */
export function buildLot(world: WorldRecipe, area: Drawing, style: Style): Partial<WorldRecipe> {
    if (world.buckets.length >= 64) throw new Error('Free a bucket before adding a building.');
    if (area.kind !== 'area') throw new Error('Draw an area for the building site.');
    if (world.pins.some(pin => pin.drawing === area.id)) throw new Error('Restore pinned placements on this area first.');
    const bucket: AssetBucket = {id: uid(), kind: 'structures', name: 'Village houses', entries: []};
    const site: Drawing = {...area, asset: '', bucket: bucket.id, border: '',
        points: area.points.map(p => ({...p, asset: '', bucket: ''}))};
    if (style === 'village') {
        bucket.entries = [{...entry('starter:cottage', 'structures'), weight: 3},
            {...entry('starter:workshop', 'structures'), length: 7, depth: 5, weight: 2}];
        site.density = 0.035;
        site.spacing = 9;
    } else {
        if (area.points.length !== 4 || area.holes.length) throw new Error('Use a rectangular area with four corners and no holes.');
        const [a, b, c, d] = area.points;
        const width = Math.hypot(a.x - b.x, a.z - b.z);
        const depth = Math.hypot(a.x - d.x, a.z - d.z);
        const orthogonal = Math.abs((a.x - b.x) * (a.x - d.x) + (a.z - b.z) * (a.z - d.z));
        const closed = Math.hypot(a.x + c.x - b.x - d.x, a.z + c.z - b.z - d.z);
        if (closed > .01 || orthogonal > .001 * width * depth || Math.min(width, depth) < 4 || Math.max(width, depth) > 16) {
            throw new Error('Draw a rectangle with sides between 4 and 16 metres. Its first edge becomes the entrance.');
        }
        const centre = point((a.x + c.x) / 2, (a.z + c.z) / 2);
        const yaw = Math.atan2(a.x - d.x, a.z - d.z) * 180 / Math.PI;
        bucket.name = style === 'cottage' ? 'Cottage' : 'Workshop';
        bucket.entries = [{...entry('starter:' + style, 'structures'), length: width, depth, yaw: [yaw, yaw]}];
        site.kind = 'point';
        site.points = [centre];
    }
    return {drawings: world.drawings.map(d => d.id === area.id ? site : d), buckets: [...world.buckets, bucket]};
}
