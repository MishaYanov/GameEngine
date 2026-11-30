import type {Vec2} from '../../../../core/editor/editor.models';

export interface WorldMapBounds {
    readonly minX: number;
    readonly minZ: number;
    readonly maxX: number;
    readonly maxZ: number;
}

export interface ProjectedWorldMapCell<T> {
    readonly cell: T;
    readonly left: number;
    readonly top: number;
    readonly width: number;
    readonly height: number;
}

export function projectWorldMap<T>(cells: readonly T[], boundsFor: (cell: T) => WorldMapBounds): {
    readonly bounds: WorldMapBounds;
    readonly cells: readonly ProjectedWorldMapCell<T>[];
} | null {
    const valid = cells.map(cell => ({cell, bounds: boundsFor(cell)})).filter(({bounds}) =>
        [bounds.minX, bounds.minZ, bounds.maxX, bounds.maxZ].every(Number.isFinite) &&
        bounds.minX < bounds.maxX && bounds.minZ < bounds.maxZ);
    if (!valid.length) return null;
    const bounds = {
        minX: Math.min(...valid.map(entry => entry.bounds.minX)),
        minZ: Math.min(...valid.map(entry => entry.bounds.minZ)),
        maxX: Math.max(...valid.map(entry => entry.bounds.maxX)),
        maxZ: Math.max(...valid.map(entry => entry.bounds.maxZ)),
    };
    return {
        bounds,
        cells: valid.map(({cell, bounds: area}) => {
            const [left, top] = projectWorldPoint(bounds, area.minX, area.minZ);
            const [right, bottom] = projectWorldPoint(bounds, area.maxX, area.maxZ);
            return {cell, left, top, width: right - left, height: bottom - top};
        }),
    };
}

export function projectWorldPoint(bounds: WorldMapBounds, x: number, z: number): Vec2 {
    return [
        (x - bounds.minX) * 100 / (bounds.maxX - bounds.minX),
        (z - bounds.minZ) * 100 / (bounds.maxZ - bounds.minZ),
    ];
}
