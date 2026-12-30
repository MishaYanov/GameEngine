import type {Vec3} from '../../../../core/editor/editor.models';
import {distribute} from './path-placement';

export const PATH_BYTES = 16 * 1024;
const MAX_PATHS = 64;

/** Transfer only local geometry. Selection and object identities belong to the receiving scene. */
export interface NamedPath {
    readonly version: 1;
    readonly name: string;
    readonly points: Vec3[];
    readonly closed: boolean;
    readonly smooth?: boolean;
}

function path(value: unknown): NamedPath {
    if (!value || typeof value !== 'object' || Array.isArray(value) ||
        Object.keys(value).some(key => !['version', 'name', 'points', 'closed', 'smooth'].includes(key))) {
        throw new Error('Expected a path with a version, name, points and loop setting.');
    }
    const {version, name, points, closed, smooth} = value as Record<string, unknown>;
    if (smooth !== undefined && typeof smooth !== 'boolean') throw new Error('Use a boolean smoothing setting.');
    if (version !== 1 || typeof closed !== 'boolean') throw new Error('Expected a version 1 path and a boolean loop setting.');
    if (typeof name !== 'string' || !name.trim() || name.length > 64 || /[\p{Cc}\p{Cs}\p{Zl}\p{Zp}]/u.test(name)) {
        throw new Error('Give the path a visible, single-line name up to 64 characters.');
    }
    if (!Array.isArray(points) || points.length > 64) throw new Error('Use up to 64 points per path.');
    const checked = points.map((point: unknown): Vec3 => {
        if (!Array.isArray(point) || point.length !== 3 ||
            !point.every(axis => typeof axis === 'number' && Number.isFinite(Math.fround(axis)))) {
            throw new Error('Each path point needs three finite coordinates.');
        }
        return [Math.fround(point[0]), Math.fround(point[1]), Math.fround(point[2])];
    });
    if (!distribute(checked, closed, 2, smooth)) throw new Error('Use distinct adjacent points, at least two for a line or three for a loop.');
    return {version, name: name.trim(), points: checked, closed, ...(smooth ? {smooth} : {})};
}

function decode(text: string, limit: number): unknown {
    if (text.length > limit || new TextEncoder().encode(text).length > limit) throw new Error('Path data exceeds the size limit.');
    try {
        return JSON.parse(text);
    } catch {
        throw new Error('Could not parse the path JSON.');
    }
}

export function importPath(text: string) {
    return path(decode(text, PATH_BYTES));
}

export function exportPath(value: NamedPath) {
    return JSON.stringify(path(value), null, 2);
}

export function savedPaths(key: string): NamedPath[] {
    const raw = localStorage.getItem(key);
    if (raw === null) return [];
    const values = decode(raw, PATH_BYTES * MAX_PATHS);
    if (!Array.isArray(values) || values.length > MAX_PATHS) throw new Error('Could not read the saved path list.');
    const paths = values.map(path);
    if (new Set(paths.map(item => item.name)).size !== paths.length) throw new Error('Duplicate saved path names.');
    return paths;
}

/** Never overwrite another inspector's changes or replace unreadable storage. */
export function storePaths(key: string, previous: NamedPath[], next: NamedPath[]): NamedPath[] {
    if (next.length > MAX_PATHS) throw new Error('Remove a saved path before adding another. This project holds 64 paths.');
    const checked = next.map(path);
    if (JSON.stringify(savedPaths(key)) !== JSON.stringify(previous)) {
        throw new Error('Saved paths changed elsewhere. Refresh the list and review your changes.');
    }
    localStorage.setItem(key, JSON.stringify(checked));
    return checked;
}
