import {validGameActionId} from '../game-input/game-input.models';
import type {Vec3} from './editor.models';

export const MAX_EFFECT_EXPRESSIONS = 16;
export const MATERIAL_PREVIEW_SIZE = 48;

export type MaterialOperation<Wire> =
    | {readonly op: 'float'; readonly value: number}
    | {readonly op: 'color'; readonly value: Vec3}
    | {readonly op: 'parameter'; readonly name: string}
    | {readonly op: 'base' | 'u' | 'v' | 'time' | 'world_y' | 'normal_y'}
    | {readonly op: 'add' | 'multiply'; readonly a: Wire; readonly b: Wire}
    | {readonly op: 'mix'; readonly a: Wire; readonly b: Wire; readonly weight: Wire}
    | {readonly op: 'sine' | 'clamp' | 'invert' | 'fract'; readonly input: Wire};

export type MaterialExpression = MaterialOperation<number>;

export interface MaterialEffect {
    readonly version: 1;
    readonly expressions: readonly MaterialExpression[];
    readonly base_color?: number;
    readonly emission?: number;
}

export type EffectPort = 'float' | 'color';

export interface MaterialEffectPreview {
    readonly size: typeof MATERIAL_PREVIEW_SIZE;
    readonly rgb: readonly number[];
    readonly reflection: {
        readonly registers: readonly EffectPort[];
        readonly parameters: Readonly<Record<string, EffectPort>>;
    };
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function byte(value: unknown): value is number {
    return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 255;
}

function port(value: unknown): value is EffectPort {
    return value === 'float' || value === 'color';
}

export function validMaterialOperation<T>(value: unknown, wire: (id: unknown) => id is T): value is MaterialOperation<T> {
    if (!record(value)) return false;
    const count = Object.keys(value).length;
    switch (value['op']) {
        case 'float':
            return count === 2 && Number.isFinite(value['value']);
        case 'color':
            return count === 2 && Array.isArray(value['value']) && value['value'].length === 3 &&
                value['value'].every(Number.isFinite);
        case 'parameter':
            return count === 2 && typeof value['name'] === 'string';
        case 'base': case 'u': case 'v': case 'time': case 'world_y': case 'normal_y':
            return count === 1;
        case 'add': case 'multiply':
            return count === 3 && wire(value['a']) && wire(value['b']);
        case 'mix':
            return count === 4 && wire(value['a']) && wire(value['b']) && wire(value['weight']);
        case 'sine': case 'clamp': case 'invert': case 'fract':
            return count === 2 && wire(value['input']);
        default:
            return false;
    }
}

/** Check the wire shape here. The native compiler validates references, outputs and port types. */
export function readMaterialEffect(value: unknown): MaterialEffect {
    if (!record(value) || value['version'] !== 1 || Object.keys(value).some(key =>
        !['version', 'expressions', 'base_color', 'emission'].includes(key))) {
        throw new Error('Use a version 1 effect with expressions and a base_color or emission output.');
    }
    const expressions = value['expressions'];
    if (!Array.isArray(expressions) || expressions.length < 1 || expressions.length > MAX_EFFECT_EXPRESSIONS)
        throw new Error('A material effect needs 1 to 16 expressions.');
    const invalid = expressions.findIndex(item => !validMaterialOperation(item, byte));
    if (invalid !== -1) throw new Error(`Effect expression ${invalid} has an unknown operation or invalid fields.`);
    const base = value['base_color'], emission = value['emission'];
    if ((base !== undefined && !byte(base)) || (emission !== undefined && !byte(emission)))
        throw new Error('Effect outputs must be nonnegative integer register indices.');
    return {
        version: 1, expressions,
        ...(base === undefined ? {} : {base_color: base}),
        ...(emission === undefined ? {} : {emission}),
    };
}

export function readMaterialEffectPreview(value: unknown): MaterialEffectPreview {
    if (!record(value) || value['size'] !== MATERIAL_PREVIEW_SIZE || !Array.isArray(value['rgb']) ||
        value['rgb'].length !== 3 * MATERIAL_PREVIEW_SIZE ** 2 || !value['rgb'].every(byte))
        throw new Error('The editor returned an invalid effect image.');
    const reflection = value['reflection'];
    if (!record(reflection) || !Array.isArray(reflection['registers']) ||
        reflection['registers'].length < 1 || reflection['registers'].length > MAX_EFFECT_EXPRESSIONS ||
        !reflection['registers'].every(port) || !record(reflection['parameters']))
        throw new Error('The editor returned invalid effect register types.');
    const parameters: Record<string, EffectPort> = {};
    const entries = Object.entries(reflection['parameters']);
    if (entries.length > reflection['registers'].length) throw new Error('Too many reflected effect parameters.');
    for (const [name, type] of entries) {
        if (!validGameActionId(name) || !port(type)) throw new Error('The editor returned an invalid effect parameter.');
        parameters[name] = type;
    }
    return {size: MATERIAL_PREVIEW_SIZE, rgb: value['rgb'], reflection: {registers: reflection['registers'], parameters}};
}
