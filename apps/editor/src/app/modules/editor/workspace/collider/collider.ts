import type {Collider, ColliderInteraction, ColliderPart, Vec3} from '../../../../core/editor/editor.models';
import {MAX_COLLIDER_PARTS} from '../../../../core/editor/editor-components';
import {parseF32} from '../../../../core/editor/authoring-number';

export type ColliderKind = 'none' | 'box' | 'oriented_box' | 'sphere' | 'compound';
export type ColliderNumberField = 'offset' | 'half_extents' | 'radius' | 'max_walkable_slope_degrees';
export type ColliderPartField = 'offset' | 'half_extents' | 'radius' | 'rotation';
export type ColliderInteractionChange =
    | {readonly kind: 'sensor'; readonly sensor: boolean}
    | {readonly kind: 'preset'; readonly layers: number; readonly sensor: boolean}
    | {readonly kind: 'filter'; readonly field: 'layers' | 'mask'; readonly value: number}
    | {readonly kind: 'layer'; readonly field: 'layers' | 'mask'; readonly bit: number; readonly enabled: boolean};

export const DEFAULT_COLLIDER_INTERACTION: ColliderInteraction = {sensor: false, layers: 1, mask: 0xffffffff};

export const COLLIDER_NUMBER_ERROR = 'Enter finite 32-bit values. Collider sizes must be positive.';

function uint32(value: number): boolean {
    return Number.isInteger(value) && value >= 0 && value <= 0xffffffff;
}

export function normalizeColliderInteraction(value?: Partial<ColliderInteraction>): ColliderInteraction {
    const sensor = value?.sensor === undefined ? DEFAULT_COLLIDER_INTERACTION.sensor : value.sensor;
    const layers = value?.layers === undefined ? DEFAULT_COLLIDER_INTERACTION.layers : value.layers;
    const mask = value?.mask === undefined ? DEFAULT_COLLIDER_INTERACTION.mask : value.mask;
    if (typeof sensor !== 'boolean' || !uint32(layers) || !uint32(mask)) {
        throw new Error('Collider layers and masks must be unsigned 32-bit integers.');
    }
    return {sensor, layers, mask};
}

export function colliderLayerEnabled(value: number, bit: number): boolean {
    if (!uint32(value) || !Number.isInteger(bit) || bit < 0 || bit > 31) {
        throw new Error('Choose a collision layer from 1 to 32.');
    }
    return ((value >>> bit) & 1) === 1;
}

export function changeColliderInteraction(collider: Collider, change: ColliderInteractionChange): Collider {
    const interaction = normalizeColliderInteraction(collider.interaction);
    if (change.kind === 'preset') {
        return {...collider, interaction: normalizeColliderInteraction({...interaction, layers: change.layers, sensor: change.sensor})};
    }
    if (change.kind === 'sensor') {
        return normalizeCollider({...collider, interaction: {...interaction, sensor: change.sensor}})!;
    }
    if (change.kind === 'filter') {
        return {...collider, interaction: normalizeColliderInteraction({...interaction, [change.field]: change.value})};
    }
    // Validate before JavaScript's bitwise operators coerce the layer and its index.
    colliderLayerEnabled(interaction[change.field], change.bit);
    const flag = (1 << change.bit) >>> 0;
    const value = change.enabled ? (interaction[change.field] | flag) >>> 0 : (interaction[change.field] & ~flag) >>> 0;
    return {...collider, interaction: {...interaction, [change.field]: value}};
}

function validF32(value: number, positive = false): boolean {
    const rounded = Math.fround(value);
    return Number.isFinite(value) && Number.isFinite(rounded) &&
        (value === 0 || rounded !== 0) && (!positive || rounded > 0);
}

export function parseColliderNumber(raw: string, positive = false): number | null {
    const value = parseF32(raw);
    return value !== null && (!positive || value > 0) ? value : null;
}

function vector(value: Vec3, positive = false): Vec3 {
    if (!value.every(component => validF32(component, positive))) throw new Error(COLLIDER_NUMBER_ERROR);
    return [...value];
}

export function normalizeCollider(value: Collider | null): Collider | null {
    if (value === null) return null;
    const offset = vector(value.offset);
    const interaction = value.interaction === undefined ? {} : {interaction: normalizeColliderInteraction(value.interaction)};
    if (value.kind === 'compound') {
        if (!value.parts.length || value.parts.length > MAX_COLLIDER_PARTS) throw new Error('Use 1 to 16 collider parts.');
        return {...value, offset, ...interaction, parts: value.parts.map(normalizeColliderPart)};
    }
    if (value.kind === 'particle_surface') return {...value, offset, ...interaction};
    if (value.kind === 'convex_hull') return {...value, offset, ...interaction};
    if (value.kind === 'static_tri_mesh') {
        if (interaction.interaction?.sensor) throw new Error('A static triangle collider must block movement.');
        return {...value, offset, ...interaction};
    }
    if (value.kind === 'heightfield') {
        if (!validF32(value.max_walkable_slope_degrees) || value.max_walkable_slope_degrees < 0 ||
            value.max_walkable_slope_degrees > 89 || interaction.interaction?.sensor) {
            throw new Error('Terrain requires blocking collision and a maximum slope from 0 to 89 degrees.');
        }
        return {...value, offset, ...interaction};
    }
    if ('half_extents' in value) return {...value, half_extents: vector(value.half_extents, true), offset, ...interaction};
    if (!validF32(value.radius, true)) throw new Error(COLLIDER_NUMBER_ERROR);
    return {kind: 'sphere', radius: value.radius, offset, ...interaction};
}

export function defaultCollider(kind: ColliderKind, offset: Vec3 = [0, 0, 0], interaction?: ColliderInteraction): Collider | null {
    if (kind === 'none') return null;
    const settings = interaction === undefined ? {} : {interaction};
    if (kind === 'sphere') return normalizeCollider({kind, radius: 0.5, offset, ...settings});
    if (kind === 'compound') return normalizeCollider({kind, parts: [defaultColliderPart('oriented_box')], offset, ...settings});
    return normalizeCollider({kind, half_extents: [0.5, 0.5, 0.5], offset, ...settings});
}

export function replaceColliderShape(kind: ColliderKind, current: Collider | null): Collider | null {
    if ((current?.kind ?? 'none') === kind) return current;
    if (current && 'half_extents' in current && (kind === 'box' || kind === 'oriented_box')) {
        return normalizeCollider({...current, kind});
    }
    if (current && kind === 'compound') {
        const part = current.kind === 'sphere' ? {...defaultColliderPart('sphere'), radius: current.radius}
            : 'half_extents' in current ? {...defaultColliderPart('oriented_box'), half_extents: current.half_extents}
                : defaultColliderPart('oriented_box');
        return defaultCompoundCollider(current, part);
    }
    return defaultCollider(kind, current?.offset, current?.interaction);
}

function defaultCompoundCollider(collider: Collider, part: ColliderPart): Collider | null {
    const interaction = collider.interaction === undefined ? {} : {interaction: collider.interaction};
    return normalizeCollider({kind: 'compound', parts: [part], offset: collider.offset, ...interaction});
}

export function sameCollider(first: Collider | null | undefined, second: Collider | null | undefined): boolean {
    if (first == null || second == null) return first == null && second == null;
    const a = normalizeColliderInteraction(first.interaction);
    const b = normalizeColliderInteraction(second.interaction);
    if (a.sensor !== b.sensor || a.layers !== b.layers || a.mask !== b.mask) return false;
    if (first.kind !== second.kind || first.offset.some((value, axis) => Math.fround(value) !== Math.fround(second.offset[axis]))) return false;
    if ('half_extents' in first && 'half_extents' in second) {
        return first.half_extents.every((value, axis) => Math.fround(value) === Math.fround(second.half_extents[axis]));
    }
    const equal = (a: readonly number[], b: readonly number[]) =>
        a === b || (a.length === b.length && a.every((v, i) => Math.fround(v) === Math.fround(b[i])));
    const equalVertices = (a: readonly Vec3[], b: readonly Vec3[]) =>
        a === b || (a.length === b.length && a.every((point, index) => equal(point, b[index])));
    if (first.kind === 'convex_hull' && second.kind === 'convex_hull') return equalVertices(first.vertices, second.vertices);
    if (first.kind === 'static_tri_mesh' && second.kind === 'static_tri_mesh') {
        return equal(first.indices, second.indices) && equalVertices(first.vertices, second.vertices);
    }
    if (first.kind === 'compound' && second.kind === 'compound') {
        return first.parts.length === second.parts.length && first.parts.every((part, index) => {
            const other = second.parts[index];
            if (!equal(part.offset, other.offset)) return false;
            if (part.kind === 'oriented_box' && other.kind === 'oriented_box') {
                return equal(part.half_extents, other.half_extents) && equal(part.rotation, other.rotation);
            }
            return part.kind === 'sphere' && other.kind === 'sphere' && Math.fround(part.radius) === Math.fround(other.radius);
        });
    }
    if (first.kind === 'particle_surface' && second.kind === 'particle_surface') {
        return equal(first.indices, second.indices) && equalVertices(first.vertices, second.vertices);
    }
    if (first.kind === 'heightfield' && second.kind === 'heightfield') {
        return first.columns === second.columns && first.rows === second.rows &&
            Math.fround(first.max_walkable_slope_degrees) === Math.fround(second.max_walkable_slope_degrees) &&
            equal(first.cell_size, second.cell_size) && equal(first.heights, second.heights) &&
            equal(first.diagonals ?? [], second.diagonals ?? []);
    }
    return first.kind === 'sphere' && second.kind === 'sphere' && Math.fround(first.radius) === Math.fround(second.radius);
}

export function defaultColliderPart(kind: 'sphere'): Extract<ColliderPart, {kind: 'sphere'}>;
export function defaultColliderPart(kind: 'oriented_box'): Extract<ColliderPart, {kind: 'oriented_box'}>;
export function defaultColliderPart(kind: ColliderPart['kind']): ColliderPart;
export function defaultColliderPart(kind: ColliderPart['kind']): ColliderPart {
    if (kind === 'sphere') return {kind, radius: 0.5, offset: [0, 0, 0]};
    return {kind, half_extents: [0.5, 0.5, 0.5], offset: [0, 0, 0], rotation: [0, 0, 0]};
}

function normalizeColliderPart(part: ColliderPart): ColliderPart {
    const offset = vector(part.offset);
    if (part.kind === 'oriented_box') {
        return {...part, offset, half_extents: vector(part.half_extents, true), rotation: vector(part.rotation)};
    }
    if (!validF32(part.radius, true)) throw new Error(COLLIDER_NUMBER_ERROR);
    return {...part, offset};
}

export function partNumber(part: ColliderPart, field: ColliderPartField, axis: 0 | 1 | 2): number {
    if (field === 'offset') return part.offset[axis];
    if (part.kind === 'oriented_box' && field !== 'radius') return part[field][axis];
    return part.kind === 'sphere' ? part.radius : 0;
}

export function changePartNumber(part: ColliderPart, field: ColliderPartField, axis: 0 | 1 | 2, value: number): ColliderPart {
    if (field === 'radius' && part.kind === 'sphere') return {...part, radius: value};
    if (field !== 'radius' && (field === 'offset' || part.kind === 'oriented_box')) {
        const previous = part.kind === 'oriented_box' ? part[field] : part.offset;
        const next: [number, number, number] = [...previous];
        next[axis] = value;
        return {...part, [field]: next};
    }
    return part;
}

export function colliderNumber(value: Collider, field: ColliderNumberField, axis: 0 | 1 | 2): number {
    if (field === 'max_walkable_slope_degrees' && value.kind === 'heightfield') return value.max_walkable_slope_degrees;
    if (field === 'offset') return value.offset[axis];
    if (field === 'half_extents' && 'half_extents' in value) return value.half_extents[axis];
    return value.kind === 'sphere' ? value.radius : 0;
}

export function changeColliderNumber(
    collider: Collider, field: ColliderNumberField, axis: 0 | 1 | 2, value: number,
): Collider {
    if (field === 'max_walkable_slope_degrees' && collider.kind === 'heightfield') {
        return {...collider, max_walkable_slope_degrees: value};
    }
    if (field === 'radius' && collider.kind === 'sphere') return {...collider, radius: value};
    if (field === 'half_extents' && 'half_extents' in collider) {
        const halfExtents: [number, number, number] = [...collider.half_extents];
        halfExtents[axis] = value;
        return {...collider, half_extents: halfExtents};
    }
    const offset: [number, number, number] = [...collider.offset];
    offset[axis] = value;
    return {...collider, offset};
}
