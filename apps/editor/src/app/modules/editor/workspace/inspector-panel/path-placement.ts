import type {SceneEntity, Vec3} from '../../../../core/editor/editor.models';

export interface PathPlacement {
    readonly key: string;
    readonly position: Vec3;
}

export function pathSelectionProblem(objects: readonly SceneEntity[]): string {
    if (objects.length < 2 || objects.length > 4096) return 'Select 2 to 4096 objects.';
    if (objects.some(object => (object.parent ?? null) !== (objects[0].parent ?? null))) {
        return 'Select roots or objects with the same parent to share one local path.';
    }
    if (objects.some(object => object.terrain_tile || object.water_surface || object.biome_provenance)) {
        return 'Exclude terrain, water and generated foliage before arranging objects.';
    }
    return '';
}

function distance(a: Vec3, b: Vec3) {
    return Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]);
}

export function between(a: Vec3, b: Vec3, fraction: number): Vec3 {
    const axis = (i: number) => Math.fround(a[i] + (b[i] - a[i]) * fraction);
    return [axis(0), axis(1), axis(2)];
}

export function endpoints(objects: readonly SceneEntity[]): Vec3[] {
    const start = objects[0].transform.position;
    const end = objects[objects.length - 1].transform.position;
    return [start, distance(start, end) ? end : [start[0] + objects.length - 1, start[1], start[2]]];
}

/** Arc length includes elevation. A closed route omits the duplicate endpoint. */
export function distribute(points: readonly Vec3[], closed: boolean, count: number) {
    if (points.length < (closed ? 3 : 2) || count < 2 || count > 4096 ||
        points.some(point => !point.every(value => Number.isFinite(Math.fround(value))))) return null;
    const path = closed ? [...points, points[0]] : points;
    const cumulative = [0];
    for (let i = 1; i < path.length; i++) {
        const length = distance(path[i - 1], path[i]);
        if (length === 0) return null;
        cumulative.push(cumulative[i - 1] + length);
    }
    const total = cumulative[cumulative.length - 1];
    const step = total / (closed ? count : count - 1);
    let segment = 1;
    const positions: Vec3[] = [];
    for (let i = 0; i < count; i++) {
        const at = !closed && i === count - 1 ? total : i * step;
        while (segment < path.length - 1 && cumulative[segment] < at) segment++;
        const before = cumulative[segment - 1];
        const after = cumulative[segment];
        positions.push(at === after ? path[segment] : between(path[segment - 1], path[segment], (at - before) / (after - before)));
    }
    return {path, positions, total, step};
}

/** Preserve aspect ratio in a fixed SVG viewBox, including vertical-only paths. */
export function diagram(path: readonly Vec3[], positions: readonly Vec3[], side: boolean) {
    const vertical = side ? 1 : 2;
    const x = path.map(point => point[0]);
    const y = path.map(point => point[vertical]);
    const minX = Math.min(...x), maxX = Math.max(...x), minY = Math.min(...y), maxY = Math.max(...y);
    const scale = Math.min(220 / (maxX - minX), 100 / (maxY - minY));
    const project = (point: Vec3) => ({
        x: 120 + (point[0] - (maxX + minX) / 2) * scale,
        y: 60 + (point[vertical] - (maxY + minY) / 2) * scale * (side ? -1 : 1),
    });
    if (!Number.isFinite(scale)) return null;
    return {
        line: path.map(project).map(p => p.x + ',' + p.y).join(' '),
        markers: positions.map(project),
    };
}
