import type {EntityKey} from './editor.models';

export const SCENE_NAVIGATION_COMMAND = 'set_scene_navigation';
export const MAX_NAVIGATION_BYTES = 2 * 1024 * 1024;
export const MAX_NAVIGATION_CELLS = 2048;
const MAX_NAVIGATION_GATES = 16384;
const MAX_NAVIGATION_FOLLOWERS = 16;

export interface SceneNavigationCell {
    readonly id: EntityKey;
    readonly min: readonly [number, number];
    readonly max: readonly [number, number];
    readonly floor_y: number;
    readonly ceiling_y: number;
    readonly surface?: readonly (readonly [number, number, number])[] | null;
}

export interface SceneNavigationGate {
    readonly entity: EntityKey;
    readonly cells: readonly [EntityKey, EntityKey];
    readonly opening?: readonly [number, number] | null;
}

export interface SceneNavigation {
    readonly schema_version: 1;
    readonly cells: readonly SceneNavigationCell[];
    readonly gates?: readonly SceneNavigationGate[];
    readonly followers?: readonly SceneNavigationFollower[];
}

export interface SceneNavigationFollower {
    readonly actor: EntityKey;
    readonly destination: EntityKey;
    readonly arrival_radius?: number;
    readonly patrol?: {readonly wait_seconds: number; readonly pause_distance: number} | null;
}

export function validSceneNavigation(value: unknown): value is SceneNavigation {
    return record(value) && value['schema_version'] === 1 && Array.isArray(value['cells']) &&
        value['cells'].length >= 1 && value['cells'].length <= MAX_NAVIGATION_CELLS &&
        value['cells'].every(validNavigationCell) &&
        (value['followers'] === undefined || validFollowers(value['followers'])) &&
        (value['gates'] === undefined || (Array.isArray(value['gates']) &&
            value['gates'].length <= (Array.isArray(value['followers']) && value['followers'].length > 0 ? 256 : MAX_NAVIGATION_GATES) &&
            value['gates'].every(validGate)));
}

function validFollowers(value: unknown): boolean {
    if (!Array.isArray(value) || value.length > MAX_NAVIGATION_FOLLOWERS) return false;
    const actors = new Set<string>();
    return value.every(follower => {
        if (!record(follower)) return false;
        const actor = follower['actor'];
        const destination = follower['destination'];
        const radius = follower['arrival_radius'];
        const patrol = follower['patrol'];
        if (patrol != null) {
            if (!record(patrol)) return false;
            const wait = patrol['wait_seconds'];
            const pause = patrol['pause_distance'];
            if (!coordinate(wait) || wait < 0 || wait > 60 || !coordinate(pause) || pause < 0 || pause > 50) return false;
        }
        if (!validId(actor) || !validId(destination) || actor === destination || actors.has(actor) ||
            (radius !== undefined && (typeof radius !== 'number' || !Number.isFinite(radius) || radius < 0.03 || radius > 2))) return false;
        actors.add(actor);
        return true;
    });
}

export function validNavigationCell(value: unknown): value is SceneNavigationCell {
    if (!record(value)) return false;
    const min = value['min'];
    const max = value['max'];
    const floor = value['floor_y'];
    const ceiling = value['ceiling_y'];
    return validId(value['id']) && pair(min) && pair(max) && min[0] < max[0] && min[1] < max[1] &&
        coordinate(floor) && coordinate(ceiling) && floor < ceiling &&
        (value['surface'] == null || validSurface(value['surface']));
}

function validSurface(value: unknown): boolean {
    return Array.isArray(value) && value.length >= 3 && value.length <= 8
        && value.every(point => Array.isArray(point) && point.length === 3 && point.every(coordinate));
}

function validGate(value: unknown): value is SceneNavigationGate {
    if (!record(value)) return false;
    const cells = value['cells'];
    const opening = value['opening'];
    return validId(value['entity']) && Array.isArray(cells) && cells.length === 2 && cells.every(validId) &&
        cells[0] !== cells[1] && (opening == null || (pair(opening) && opening[0] < opening[1]));
}

function pair(value: unknown): value is [number, number] {
    return Array.isArray(value) && value.length === 2 && value.every(coordinate);
}

function coordinate(value: unknown): value is number {
    return typeof value === 'number' && Math.abs(value) <= 100_000;
}

function validId(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0 && value.length <= 256 && !/[\s\p{Cc}]/u.test(value);
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}
