import {readMaterialRecord} from '../../../../core/editor/material-assets.models';
import {readShaderGraph, type ShaderGraph} from '../../../../core/editor/shader-graph.models';
import {connectionError, graphDocumentError, graphPorts} from '../../../../shared/components/graph/graph.models';
import {STANDARD_SURFACE} from './material-draft';
import {INVERT_BASE} from './material-effect-draft';
import {shaderDocument} from './shader-graph-canvas';
import {
    addShaderSubgraph, newShaderNode, OUTPUT_NODE, removeShaderNode, removeShaderSubgraph, replaceCanvas,
    shaderCanvas, shaderGraphProblem, starterGraph, wireShader,
} from './shader-graph-draft';

describe('surface shader canvas', () => {
    it('round-trips node positions, outputs and subgraphs without flattening the authored graph', () => {
        const graph = addShaderSubgraph(starterGraph());
        const asset = {id: '11111111-1111-4111-8111-111111111111', path: 'materials/a.material.json',
            fingerprint: 'a'.repeat(64), definition: {...STANDARD_SURFACE, shader_graph: graph}};
        expect(readMaterialRecord(JSON.parse(JSON.stringify(asset)))).toEqual(asset);
        expect(() => readMaterialRecord({...asset, definition: {...asset.definition, effect: INVERT_BASE}})).toThrow('one effect');
        expect(removeShaderSubgraph(graph, 'group1')).toEqual(starterGraph());
        for (const malformed of [
            {...graph, version: 1}, {...graph, nodes: [...graph.nodes, graph.nodes[0]]},
            {...graph, subgraphs: [{id: 'group1', nodes: graph.nodes, output: 'invert'}]},
            {...graph, nodes: [{id: 'base', op: 'base', position: {x: 0, y: Infinity}}]},
            {...graph, nodes: [{id: 'base', op: 'add', a: 0, b: 1, position: {x: 0, y: 1}}]},
        ]) expect(() => readShaderGraph(malformed)).toThrow();
    });

    it('infers types across calls, shares a source between outputs and excludes cycles or wrong slots', () => {
        const graph = addShaderSubgraph(starterGraph());
        const expanded: ShaderGraph = {...graph, emission: graph.base_color,
            nodes: [...graph.nodes, newShaderNode(graph, 'float'), newShaderNode(graph, 'mix')]};
        const document = shaderDocument(expanded, expanded, []);
        expect(graphDocumentError(document)).toBeNull();
        const node = document.nodes.find(node => node.id === expanded.base_color)!;
        expect(graphPorts(node, 'output')[0].type).toBe('color');
        const wire = (from: string, target: string, port: string) =>
            connectionError(document, {node: from, port: 'result'}, {node: target, port});
        expect(wire('float1', OUTPUT_NODE, 'emission')).toContain('float to color');
        expect(wire('base', 'mix1', 'weight')).toContain('color to float');
        expect(wire('float1', 'mix1', 'weight')).toBeNull();
        expect(wire('call1', 'invert', 'input')).toContain('cycle');
        expect(shaderGraphProblem(expanded)).toContain('mix1');
    });

    it('edits reusable subgraphs in isolation and clears dangling wires after removal', () => {
        const graph = addShaderSubgraph(starterGraph());
        const canvas = shaderCanvas(graph, 'group1');
        const invert = newShaderNode(canvas, 'invert');
        const withNode = wireShader({...canvas, nodes: [...canvas.nodes, invert]}, invert.id, 'input', 'input');
        const next = replaceCanvas(graph, 'group1', wireShader(withNode, OUTPUT_NODE, 'output', invert.id));
        expect(readShaderGraph(next)).toEqual(next);
        expect(next.nodes).toBe(graph.nodes);
        expect(shaderGraphProblem(next)).toBeNull();
        const current = shaderCanvas(next, 'group1');
        expect(graphDocumentError(shaderDocument(next, current, []))).toBeNull();
        expect(removeShaderNode(current, 'input')).toBe(current);
        expect(removeShaderNode(current, invert.id).output).toBe('');
        expect(shaderGraphProblem(replaceCanvas(next, '', removeShaderNode(next, 'base')))).toContain('invert');
    });
});
