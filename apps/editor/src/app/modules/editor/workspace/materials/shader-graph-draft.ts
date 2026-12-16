import {type ShaderGraph, type ShaderNode, type ShaderOperation, MAX_SHADER_NODES,
    MAX_SHADER_SUBGRAPHS} from '../../../../core/editor/shader-graph.models';

export type ShaderKind = ShaderOperation['op'];
export type ShaderCanvas = Pick<ShaderGraph, 'nodes' | 'base_color' | 'emission'> & {readonly output?: string};
export type ShaderInput = 'a' | 'b' | 'weight' | 'input';
export const OUTPUT_NODE = '$output';
export const NODE_LABELS: Record<ShaderKind, string> = {
    base: 'Base texture', color: 'Color', float: 'Float', parameter: 'Parameter',
    u: 'UV · U', v: 'UV · V', time: 'Time', world_y: 'World Y', normal_y: 'Normal Y',
    add: 'Add', multiply: 'Multiply', mix: 'Mix', sine: 'Sine', clamp: 'Clamp',
    invert: 'Invert', fract: 'Fraction', input: 'Input', call: 'Call subgraph',
};

export function starterGraph(): ShaderGraph {
    return {version: 2, nodes: [
        {id: 'base', op: 'base', position: {x: 0, y: 0}},
        {id: 'invert', op: 'invert', input: 'base', position: {x: 248, y: 0}},
    ], base_color: 'invert'};
}

export function shaderInputs(node: ShaderNode): readonly ShaderInput[] {
    if ('input' in node) return ['input'];
    if ('weight' in node) return ['a', 'b', 'weight'];
    return 'a' in node ? ['a', 'b'] : [];
}

export function wireSource(canvas: ShaderCanvas, id: string, port: string): string {
    if (id === OUTPUT_NODE) {
        return (port === 'base_color' || port === 'emission' || port === 'output') ? canvas[port] ?? '' : '';
    }
    const node = canvas.nodes.find(item => item.id === id);
    if (!node) return '';
    if (port === 'input' && 'input' in node) return node.input;
    if (port === 'weight' && 'weight' in node) return node.weight;
    if ((port === 'a' || port === 'b') && 'a' in node) return node[port];
    return '';
}

export function shaderCanvas(graph: ShaderGraph, scope: string): ShaderCanvas {
    return graph.subgraphs?.find(item => item.id === scope) ?? graph;
}

export function replaceCanvas(graph: ShaderGraph, scope: string, canvas: ShaderCanvas): ShaderGraph {
    if (scope) return {...graph, subgraphs: graph.subgraphs?.map(item =>
        item.id === scope ? {id: scope, nodes: canvas.nodes, output: canvas.output ?? ''} : item)};
    return {
        version: 2, nodes: canvas.nodes,
        ...(canvas.base_color ? {base_color: canvas.base_color} : {}),
        ...(canvas.emission ? {emission: canvas.emission} : {}),
        ...(graph.subgraphs?.length ? {subgraphs: graph.subgraphs} : {}),
    };
}

export function wireShader(canvas: ShaderCanvas, id: string, port: string, source: string): ShaderCanvas {
    if (id === OUTPUT_NODE) {
        if (port === 'output' || port === 'base_color' || port === 'emission') return {...canvas, [port]: source};
        return canvas;
    }
    return {...canvas, nodes: canvas.nodes.map(node => node.id === id && shaderInputs(node).some(key => key === port)
        ? {...node, [port]: source} : node)};
}

export function removeShaderNode(canvas: ShaderCanvas, id: string, bypass = ''): ShaderCanvas {
    const node = canvas.nodes.find(item => item.id === id);
    if (!node || node.op === 'input') return canvas;
    let next: ShaderCanvas = {...canvas, nodes: canvas.nodes.filter(item => item.id !== id)};
    for (const target of next.nodes) {
        for (const port of shaderInputs(target)) {
            if (wireSource(canvas, target.id, port) === id) next = wireShader(next, target.id, port, bypass);
        }
    }
    for (const port of ['base_color', 'emission', 'output'] as const) {
        if (canvas[port] === id) next = wireShader(next, OUTPUT_NODE, port, bypass);
    }
    return next;
}

function nextId(items: readonly {id: string}[], prefix: string): string {
    let index = 1;
    while (items.some(item => item.id === prefix + index)) index++;
    return prefix + index;
}

function operation(kind: ShaderKind, name: string): ShaderOperation {
    switch (kind) {
        case 'float': return {op: kind, value: 0.5};
        case 'color': return {op: kind, value: [1, 1, 1]};
        case 'parameter': return {op: kind, name};
        case 'add': case 'multiply': return {op: kind, a: '', b: ''};
        case 'mix': return {op: kind, a: '', b: '', weight: ''};
        case 'sine': case 'invert': case 'clamp': case 'fract': return {op: kind, input: ''};
        case 'call': return {op: kind, name, input: ''};
        default: return {op: kind};
    }
}

export function newShaderNode(canvas: ShaderCanvas, kind: ShaderKind, name = ''): ShaderNode {
    let position = {x: 0, y: 0};
    for (let index = 0; index <= MAX_SHADER_NODES; index++) {
        position = {x: (index % 3) * 248, y: Math.floor(index / 3) * 164};
        if (!canvas.nodes.some(node => Math.abs(node.position.x - position.x) < 224 &&
            Math.abs(node.position.y - position.y) < 148)) break;
    }
    return {id: nextId(canvas.nodes, kind), position, ...operation(kind, name)};
}

/** Insert an identity call on the active surface output so a new subgraph previews immediately. */
export function addShaderSubgraph(graph: ShaderGraph): ShaderGraph {
    const existing = graph.subgraphs ?? [];
    if (existing.length >= MAX_SHADER_SUBGRAPHS || graph.nodes.length >= MAX_SHADER_NODES) return graph;
    const id = nextId(existing, 'group');
    const group = {id, nodes: [{id: 'input', op: 'input', position: {x: 0, y: 0}}], output: 'input'} as const;
    const port = graph.base_color || !graph.emission ? 'base_color' : 'emission';
    const call = {...newShaderNode(graph, 'call', id), op: 'call', name: id, input: graph[port] ?? ''} as const;
    return {...graph, [port]: call.id, nodes: [...graph.nodes, call], subgraphs: [...existing, group]};
}

export function removeShaderSubgraph(graph: ShaderGraph, id: string): ShaderGraph {
    let canvas: ShaderCanvas = graph;
    for (const item of graph.nodes) {
        const current = canvas.nodes.find(node => node.id === item.id);
        if (current?.op === 'call' && current.name === id) canvas = removeShaderNode(canvas, current.id, current.input);
    }
    return replaceCanvas({...graph, subgraphs: graph.subgraphs?.filter(group => group.id !== id)}, '', canvas);
}

export function shaderGraphProblem(graph: ShaderGraph): string | null {
    if (!graph.base_color && !graph.emission) return 'Connect a color to Base color or Emission.';
    for (const canvas of [graph, ...(graph.subgraphs ?? [])]) {
        const location = 'id' in canvas ? canvas.id : 'Surface';
        if ('output' in canvas && !canvas.output) return 'Choose an output for ' + location + '.';
        for (const node of canvas.nodes) {
            const label = location + ' / ' + node.id;
            if ((node.op === 'float' && !Number.isFinite(node.value)) ||
                (node.op === 'color' && !node.value.every(Number.isFinite))) return 'Enter a finite value for ' + label + '.';
            if (node.op === 'parameter' && !node.name) return 'Choose a float or color parameter for ' + label + '.';
            for (const port of shaderInputs(node)) {
                if (!wireSource(canvas, node.id, port)) return 'Connect ' + port + ' on ' + label + '.';
            }
        }
    }
    return null;
}
