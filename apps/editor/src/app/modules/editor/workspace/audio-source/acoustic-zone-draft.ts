import {parseF32} from '../../../../core/editor/authoring-number';
import {type AcousticZone, validAcousticZoneId} from '../../../../core/editor/scene-acoustics.models';

export const acousticAxes = ['x', 'y', 'z'] as const;
export const acousticRoomFields = [
    {key: 'dry_gain', label: 'Direct gain', min: 0, max: 1},
    {key: 'wet_gain', label: 'Reverb gain', min: 0, max: 1},
    {key: 'decay_seconds', label: 'Decay (s)', min: 0.1, max: 8},
    {key: 'damping', label: 'Damping', min: 0, max: 1},
] as const;

const DEFAULT_BOUNDS = {min: [-4, -1, -4], max: [4, 3, 4]} as const;
const DEFAULT_ROOM = {dry_gain: 1, wet_gain: 0.25, decay_seconds: 1.2, damping: 0.55};

export function acousticZoneDraft(id: string, zone: AcousticZone | null) {
    const bounds = zone?.bounds ?? DEFAULT_BOUNDS;
    const room = zone?.room ?? DEFAULT_ROOM;
    const vector = ([x, y, z]: readonly [number, number, number]) => ({x: String(x), y: String(y), z: String(z)});
    return {
        id: zone?.id ?? id,
        min: vector(bounds.min), max: vector(bounds.max),
        priority: String(zone?.priority ?? 0),
        room: {dry_gain: String(room.dry_gain), wet_gain: String(room.wet_gain),
            decay_seconds: String(room.decay_seconds), damping: String(room.damping)},
    };
}

export function acousticZoneFromDraft(draft: ReturnType<typeof acousticZoneDraft>): AcousticZone {
    if (!validAcousticZoneId(draft.id)) throw new Error('Zone ID is required and cannot contain whitespace.');
    if (!/^[+-]?\d{1,11}$/.test(draft.priority.trim())) throw new Error('Priority must be a whole number.');
    const priority = Number(draft.priority);
    if (priority < -2147483648 || priority > 2147483647) throw new Error('Priority must fit a signed 32-bit integer.');
    const vector = (value: typeof draft.min, bound: string) => [
        zoneNumber(value.x, `${bound} X`), zoneNumber(value.y, `${bound} Y`), zoneNumber(value.z, `${bound} Z`),
    ] as const;
    const min = vector(draft.min, 'Minimum');
    const max = vector(draft.max, 'Maximum');
    if (min.some((coordinate, axis) => Math.fround(coordinate) >= Math.fround(max[axis]))) {
        throw new Error('Each maximum bound must exceed its minimum.');
    }
    const roomValue = (field: typeof acousticRoomFields[number]) => zoneNumber(draft.room[field.key], field.label, field.min, field.max);
    const [dry, wet, decay, damping] = acousticRoomFields.map(roomValue);
    return {id: draft.id, bounds: {min, max}, priority,
        room: {dry_gain: dry, wet_gain: wet, decay_seconds: decay, damping}};
}

export function equalAcousticZone(a: AcousticZone, b: AcousticZone): boolean {
    return a.id === b.id && a.priority === b.priority && acousticRoomFields.every(({key}) => a.room[key] === b.room[key]) &&
        a.bounds.min.every((coordinate, axis) => coordinate === b.bounds.min[axis] && a.bounds.max[axis] === b.bounds.max[axis]);
}

function zoneNumber(text: string, label: string, min = -Infinity, max = Infinity): number {
    const value = parseF32(text);
    if (value === null || value < min || value > max) {
        throw new Error(Number.isFinite(min) ? `${label} must be between ${min} and ${max}.` : `${label} must be finite.`);
    }
    return value;
}
