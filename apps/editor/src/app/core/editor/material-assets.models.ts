import {validGameActionId} from '../game-input/game-input.models';
import {validCatalogAssetId} from './asset-identity.models';
import {materialFloat, validMaterialFloat} from './material-float.models';
import {type MaterialEffect, readMaterialEffect} from './material-effect.models';
import {type ShaderGraph, readShaderGraph} from './shader-graph.models';
import type {Vec2, Vec3, Vec4} from './editor.models';

export const MAX_MATERIAL_PARAMETERS = 64;
export const MATERIAL_SUFFIX = '.material.json';
export const MAX_SATURATION_RADIUS = 100_000;
export const MAX_PROBE_HALF_EXTENT = 100_000;

export type MaterialValue =
    | {readonly type: 'float' | 'integer'; readonly value: number}
    | {readonly type: 'boolean'; readonly value: boolean}
    | {readonly type: 'vector2'; readonly value: Vec2}
    | {readonly type: 'vector3'; readonly value: Vec3}
    | {readonly type: 'color' | 'vector4'; readonly value: Vec4}
    | {readonly type: 'texture'; readonly value: string};

export type MaterialParameters = Readonly<Record<string, MaterialValue>>;

export interface MaterialDefinition {
    readonly schema_version: 1;
    readonly parameters: MaterialParameters;
    readonly effect?: MaterialEffect;
    readonly shader_graph?: ShaderGraph;
}

export interface MaterialBinding {
    readonly asset_id: string;
    readonly overrides?: MaterialParameters;
}

export interface MaterialAsset {
    readonly id: string;
    readonly path: string;
    readonly fingerprint: string;
}

export interface MaterialRecord extends MaterialAsset {
    readonly definition: MaterialDefinition;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function finite(value: unknown): value is number {
    return typeof value === 'number' && Number.isFinite(Math.fround(value));
}

function unit(value: unknown): boolean {
    return finite(value) && value >= 0 && value <= 1;
}

export function validMaterialValue(name: string, entry: unknown): entry is MaterialValue {
    if (!validGameActionId(name) || !record(entry) || Object.keys(entry).length !== 2) return false;
    const type = entry['type'], value = entry['value'];
    if (materialFloat(name)) return type === 'float' && validMaterialFloat(name, value);
    if (name === 'saturation_mask' || name === 'planar_reflection') return type === 'float' && unit(value);
    if (name === 'reflection_probe') {
        if (type !== 'vector4' || !Array.isArray(value) || value.length !== 4) return false;
        const [x, y, z, intensity] = value;
        return [x, y, z].every(size => finite(size) && Math.fround(size) > 0 && size <= MAX_PROBE_HALF_EXTENT) &&
            unit(intensity);
    }
    if (name === 'saturation_sphere') {
        if (type !== 'vector3' || !Array.isArray(value) || value.length !== 3) return false;
        const [radius, feather, weight] = value;
        return finite(radius) && Math.fround(radius) > 0 && radius <= MAX_SATURATION_RADIUS &&
            finite(feather) && feather >= 0 && feather <= radius && unit(weight);
    }
    if (name === 'base_color' && type !== 'color') return false;
    switch (type) {
        case 'float': return finite(value);
        case 'integer': return typeof value === 'number' && Number.isInteger(value) && value >= -2147483648 && value <= 2147483647;
        case 'boolean': return typeof value === 'boolean';
        case 'texture': return validCatalogAssetId(value);
        case 'color': return Array.isArray(value) && value.length === 4 && value.every(unit);
        case 'vector2':
        case 'vector3':
        case 'vector4':
            return Array.isArray(value) && value.length === Number(type.at(-1)) && value.every(finite);
        default: return false;
    }
}

function validParameters(parameters: unknown): parameters is MaterialParameters {
    return record(parameters) && Object.keys(parameters).length <= MAX_MATERIAL_PARAMETERS &&
        Object.entries(parameters).every(([name, value]) => validMaterialValue(name, value));
}

export function validMaterialBinding(value: unknown): value is MaterialBinding {
    return record(value) && Object.keys(value).every(key => key === 'asset_id' || key === 'overrides') &&
        validCatalogAssetId(value['asset_id']) && (value['overrides'] === undefined || validParameters(value['overrides']));
}

export function validMaterialPath(path: string): boolean {
    return path.endsWith(MATERIAL_SUFFIX) && !/[:\\\p{Cc}]/u.test(path) &&
        path.split('/').every(part => !!part.trim() && part !== '.' && part !== '..') &&
        path.slice(path.lastIndexOf('/') + 1, -MATERIAL_SUFFIX.length).trim().length > 0;
}

function validEntry(value: unknown): value is MaterialAsset {
    return record(value) && validCatalogAssetId(value['id']) &&
        typeof value['path'] === 'string' && validMaterialPath(value['path']) &&
        typeof value['fingerprint'] === 'string' && /^[0-9a-f]{64}$/.test(value['fingerprint']);
}

export function readMaterialCatalog(value: unknown): readonly MaterialAsset[] {
    if (!Array.isArray(value) || !value.every(validEntry) || new Set(value.map(asset => asset.id)).size !== value.length)
        throw new Error('The editor returned an invalid material catalog.');
    return value;
}

export function readMaterialRecord(value: unknown): MaterialRecord {
    if (!record(value) || !validEntry(value)) throw new Error('The editor returned invalid material metadata.');
    const definition = value['definition'];
    if (!record(definition) || definition['schema_version'] !== 1 || !validParameters(definition['parameters']))
        throw new Error('The editor returned an invalid material definition.');
    const effect = definition['effect'];
    const graph = definition['shader_graph'];
    if (effect != null && graph != null) throw new Error('A material can have one effect or one shader graph.');
    return {...value, definition: {
        schema_version: 1, parameters: definition['parameters'],
        ...(effect == null ? {} : {effect: readMaterialEffect(effect)}),
        ...(graph == null ? {} : {shader_graph: readShaderGraph(graph)}),
    }};
}
