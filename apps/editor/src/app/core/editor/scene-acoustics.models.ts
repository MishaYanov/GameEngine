import type {EntityKey, Vec3} from './editor.models';

export const SCENE_ACOUSTICS_COMMAND = 'set_scene_acoustics';
export const MAX_ACOUSTIC_ZONES = 32;

export interface RoomAcoustics {
    readonly dry_gain: number;
    readonly wet_gain: number;
    readonly decay_seconds: number;
    readonly damping: number;
}

export interface AcousticZone {
    readonly id: EntityKey;
    readonly bounds: {readonly min: Vec3; readonly max: Vec3};
    readonly priority: number;
    readonly room: RoomAcoustics;
}

export interface SceneAcoustics {
    readonly zones?: readonly AcousticZone[];
}

export function validAcousticZoneId(value: unknown): value is EntityKey {
    return typeof value === 'string' && value.length > 0 && !/\p{White_Space}/u.test(value);
}

export function validSceneAcoustics(value: unknown): value is SceneAcoustics {
    if (!record(value) || !Object.keys(value).every(key => key === 'zones')) return false;
    const zones = value['zones'];
    if (zones === undefined) return true;
    return Array.isArray(zones) && zones.length <= MAX_ACOUSTIC_ZONES && zones.every(validZone) &&
        new Set(zones.map(zone => zone.id)).size === zones.length;
}

function validZone(value: unknown): value is AcousticZone {
    if (!record(value) || !Object.keys(value).every(key => ['id', 'bounds', 'priority', 'room'].includes(key))) return false;
    const {id, bounds, priority, room} = value;
    if (!validAcousticZoneId(id) || !inRange(priority, -2147483648, 2147483647) || !Number.isInteger(priority) ||
        !record(bounds) || !Object.keys(bounds).every(key => key === 'min' || key === 'max') ||
        !record(room) || !Object.keys(room).every(key => ['dry_gain', 'wet_gain', 'decay_seconds', 'damping'].includes(key))) return false;
    const {min, max} = bounds;
    return validBoundsVector(min) && validBoundsVector(max) && min.every((coordinate, axis) => Math.fround(coordinate) < Math.fround(max[axis])) &&
        inRange(room['dry_gain'], 0, 1) && inRange(room['wet_gain'], 0, 1) &&
        inRange(room['decay_seconds'], 0.1, 8) && inRange(room['damping'], 0, 1);
}

function validBoundsVector(value: unknown): value is Vec3 {
    return Array.isArray(value) && value.length === 3 && value.every(coordinate =>
        typeof coordinate === 'number' && Number.isFinite(Math.fround(coordinate)));
}

function inRange(value: unknown, min: number, max: number): value is number {
    return typeof value === 'number' && value >= min && value <= max;
}

function record(value: unknown): value is Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}
