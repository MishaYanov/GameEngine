import {type MaterialOperation, validMaterialOperation} from './material-effect.models';

export const MAX_SHADER_NODES = 17;
export const MAX_SHADER_SUBGRAPHS = 4;

export type ShaderOperation = MaterialOperation<string> | {readonly op: 'input'} |
    {readonly op: 'call'; readonly name: string; readonly input: string};

export type ShaderNode = ShaderOperation & {
    readonly id: string;
    readonly position: {readonly x: number; readonly y: number};
};

export interface ShaderSubgraph {
    readonly id: string;
    readonly nodes: readonly ShaderNode[];
    readonly output: string;
}

export interface ShaderGraph {
    readonly version: 2;
    readonly nodes: readonly ShaderNode[];
    readonly base_color?: string;
    readonly emission?: string;
    readonly subgraphs?: readonly ShaderSubgraph[];
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function validId(value: unknown): value is string {
    return typeof value === 'string' && /^[a-zA-Z0-9_.-]{1,128}$/.test(value);
}

function coordinate(value: unknown): value is number {
    return typeof value === 'number' && Math.abs(value) <= 1_000_000;
}

function validNode(value: unknown): value is ShaderNode {
    if (!record(value)) return false;
    const {id, position, ...operation} = value;
    if (!validId(id) || !record(position) || Object.keys(position).length !== 2 ||
        !coordinate(position['x']) || !coordinate(position['y'])) return false;
    if (operation['op'] === 'input') return Object.keys(operation).length === 1;
    if (operation['op'] === 'call') return Object.keys(operation).length === 3 &&
        validId(operation['name']) && validId(operation['input']);
    return validMaterialOperation(operation, validId);
}

function validNodes(value: unknown, subgraph: boolean): value is readonly ShaderNode[] {
    if (!Array.isArray(value) || !value.length || value.length > MAX_SHADER_NODES || !value.every(validNode))
        return false;
    return new Set(value.map(node => node.id)).size === value.length &&
        value.filter(node => node.op === 'input').length === Number(subgraph) &&
        (!subgraph || !value.some(node => node.op === 'call'));
}

function validSubgraph(value: unknown): value is ShaderSubgraph {
    return record(value) && Object.keys(value).length === 3 && validId(value['id']) &&
        validNodes(value['nodes'], true) && validId(value['output']);
}

/** The native compiler owns reachability, cycles, type inference and the expanded instruction budget. */
export function readShaderGraph(value: unknown): ShaderGraph {
    if (!record(value) || value['version'] !== 2 || !validNodes(value['nodes'], false) ||
        Object.keys(value).some(key => !['version', 'nodes', 'subgraphs', 'base_color', 'emission'].includes(key)))
        throw new Error('The editor returned an invalid version 2 shader graph.');
    const base = value['base_color'], emission = value['emission'], subgraphs = value['subgraphs'];
    if ((base === undefined && emission === undefined) || (base !== undefined && !validId(base)) ||
        (emission !== undefined && !validId(emission))) throw new Error('Invalid shader graph outputs.');
    if (subgraphs !== undefined && (!Array.isArray(subgraphs) || subgraphs.length > MAX_SHADER_SUBGRAPHS ||
        !subgraphs.every(validSubgraph) || new Set(subgraphs.map(item => item.id)).size !== subgraphs.length))
        throw new Error('Invalid shader subgraphs.');
    return {
        version: 2, nodes: value['nodes'],
        ...(base === undefined ? {} : {base_color: base}),
        ...(emission === undefined ? {} : {emission}),
        ...(subgraphs === undefined ? {} : {subgraphs}),
    };
}
