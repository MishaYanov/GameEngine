import type {EffectPort} from '../../../../core/editor/material-effect.models';
import type {ShaderGraph, ShaderNode} from '../../../../core/editor/shader-graph.models';
import type {GraphConnection, GraphDocument, GraphNode, GraphPoint, GraphPort} from '../../../../shared/components/graph/graph.models';
import type {ParameterDraft} from './material-draft';
import {NODE_LABELS, OUTPUT_NODE, type ShaderCanvas, shaderInputs, wireSource} from './shader-graph-draft';

type Port = EffectPort | 'surface_value';
const EITHER: Port = 'surface_value';

/** Partial wiring can leave a port polymorphic. Native compilation checks all concrete call sites. */
function inferTypes(graph: ShaderGraph, canvas: ShaderCanvas, parameters: readonly ParameterDraft[], argument: Port): Map<string, Port> {
    const types = new Map<string, Port>();
    const resolve = (id: string): Port => {
        const cached = types.get(id);
        if (cached) return cached;
        const node = canvas.nodes.find(item => item.id === id);
        if (!node) return EITHER;
        types.set(id, EITHER);
        const type = result(node);
        types.set(id, type);
        return type;
    };
    const result = (node: ShaderNode): Port => {
        switch (node.op) {
            case 'color': case 'base': return 'color';
            case 'float': case 'u': case 'v': case 'normal_y': case 'world_y': case 'time': return 'float';
            case 'input': return argument;
            case 'parameter': {
                const type = parameters.find(row => row.name === node.name)?.type;
                return type === 'float' || type === 'color' ? type : EITHER;
            }
            case 'add': case 'multiply': {
                const a = resolve(node.a), b = resolve(node.b);
                if (a === 'color' || b === 'color') return 'color';
                return a === 'float' && b === 'float' ? 'float' : EITHER;
            }
            case 'mix': {
                const a = resolve(node.a), b = resolve(node.b);
                return a === b || b === EITHER ? a : a === EITHER ? b : EITHER;
            }
            case 'call': {
                const group = graph.subgraphs?.find(item => item.id === node.name);
                if (!group || canvas !== graph) return EITHER;
                return inferTypes(graph, group, parameters, resolve(node.input)).get(group.output) ?? EITHER;
            }
            default: return resolve(node.input);
        }
    };
    for (const node of canvas.nodes) resolve(node.id);
    return types;
}

function title(node: ShaderNode): string {
    const name = NODE_LABELS[node.op];
    if (node.op === 'parameter' || node.op === 'call') return name + ' · ' + (node.name || 'Choose');
    if (node.op === 'float') return name + ' · ' + (Number.isFinite(node.value) ? node.value : 'Edit');
    return name;
}

/** Project node-ID references into the shared managed graph. Output placement is a view preference. */
export function shaderDocument(graph: ShaderGraph, canvas: ShaderCanvas, parameters: readonly ParameterDraft[],
    outputPosition: GraphPoint | null = null): GraphDocument {
    const types = inferTypes(graph, canvas, parameters, EITHER);
    const connections: GraphConnection[] = [];
    function input(target: string, id: string, label: string, type: Port): GraphPort {
        const source = wireSource(canvas, target, id);
        const actual = types.get(source);
        if (actual) {
            connections.push({id: target + ':' + id, from: {node: source, port: 'result'}, to: {node: target, port: id}});
            // A parameter type can change after wiring. Keep that edge editable while showing the expected type.
            if (type !== EITHER && actual !== EITHER && actual !== type)
                return {id, label: label + ' needs ' + type, type: EITHER};
        }
        return {id, label, type};
    }
    const nodes: GraphNode[] = canvas.nodes.map(node => {
        const inputs = shaderInputs(node).map(port => {
            if (port === 'input') return input(node.id, port, 'Input', EITHER);
            if (port === 'weight') return input(node.id, port, 'Weight', 'float');
            const other = node.op === 'mix' ? types.get(port === 'a' ? node.b : node.a) : undefined;
            return input(node.id, port, port.toUpperCase(), other ?? EITHER);
        });
        return {id: node.id, kind: 'surface.node', position: node.position,
            values: {title: title(node), inputs, result: types.get(node.id) ?? EITHER}};
    });
    const surface = canvas === graph;
    const inputs = surface ? [
        input(OUTPUT_NODE, 'base_color', 'Base color', 'color'),
        input(OUTPUT_NODE, 'emission', 'Emission', 'color'),
    ] : [input(OUTPUT_NODE, 'output', 'Result', EITHER)];
    nodes.push({
        id: OUTPUT_NODE, kind: 'surface.node',
        position: outputPosition ?? {x: Math.max(0, ...nodes.map(node => node.position.x)) + 248, y: 0},
        values: {title: surface ? 'Surface outputs' : 'Return', inputs, result: ''},
    });
    return {version: 1, domain: 'surface', nodes, connections};
}
