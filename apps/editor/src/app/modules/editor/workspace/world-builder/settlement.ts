import {type AssetBucket, type Drawing, type WorldRecipe, entry, point, uid} from './world-builder.models';

type Style = 'cottage' | 'workshop' | 'village';

export interface LotOptions {
    floors?: number;
    spacing?: number;
    workshops?: number;
    density?: number;
}

/** Keep the drawing ID so references survive a conversion. The original remains in draft Undo. */
export function buildLot(world: WorldRecipe, area: Drawing, style: Style, options: LotOptions = {}): Partial<WorldRecipe> {
    if (world.buckets.length >= 64) throw new Error('Free a bucket before adding a building.');
    if (area.kind !== 'area') throw new Error('Draw an area for the building site.');
    if (world.pins.some(pin => pin.drawing === area.id)) throw new Error('Restore pinned placements on this area first.');
    const bucket: AssetBucket = {id: uid(), kind: 'structures', name: 'Village houses', entries: []};
    const site: Drawing = {...area, asset: '', bucket: bucket.id, border: '',
        points: area.points.map(p => ({...p, asset: '', bucket: ''}))};
    const floors = options.floors ?? 1;
    if (floors !== 1 && floors !== 2) throw new Error('Choose one or two floors.');
    if (style === 'village') {
        const {workshops = 40, density = .035, spacing = 9} = options;
        if (!(workshops >= 0 && workshops <= 100 && spacing >= 6 && spacing <= 128 && density >= .001 && density <= .2)) {
            throw new Error('Use a workshop share of 0–100%, spacing of 6–128 m and 1–200 candidate lots per 1,000 m².');
        }
        bucket.entries = [
            {...entry('starter:cottage', 'structures'), floors, depth: floors === 2 ? 8 : 4, weight: 100 - workshops},
            {...entry('starter:workshop', 'structures'), floors, length: 7, depth: floors === 2 ? 8 : 5, weight: workshops},
        ].filter(e => e.weight > 0);
        site.density = density;
        site.spacing = spacing;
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
        if (floors === 2 && (width < 6 || depth < 8)) {
            throw new Error('A stairwell needs a first edge at least 6 m wide and a depth of 8 m.');
        }
        const centre = point((a.x + c.x) / 2, (a.z + c.z) / 2);
        const yaw = Math.atan2(a.x - d.x, a.z - d.z) * 180 / Math.PI;
        bucket.name = style === 'cottage' ? 'Cottage' : 'Workshop';
        bucket.entries = [{...entry('starter:' + style, 'structures'), length: width, depth, floors, yaw: [yaw, yaw]}];
        site.kind = 'point';
        site.points = [centre];
    }
    return {drawings: world.drawings.map(d => d.id === area.id ? site : d), buckets: [...world.buckets, bucket]};
}
