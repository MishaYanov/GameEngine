import {effects, installEffects} from './effect-fixture.mjs';

const node = (id, x, y, op, fields = {}) => ({id, position: {x, y}, op, ...fields});
const reverse = {
    version: 2,
    nodes: [node('source', 0, 30, 'base'), node('output', 240, 30, 'call', {name: 'flip', input: 'source'})],
    subgraphs: [{
        id: 'flip', output: 'inv',
        nodes: [node('arg', 0, 20, 'input'), node('inv', 240, 20, 'invert', {input: 'arg'})],
    }],
    base_color: 'output',
};
const gradient = {
    version: 2,
    nodes: [
        node('red', 0, 0, 'parameter', {name: 'accent'}),
        node('blue', 0, 135, 'color', {value: [0, 0, 1]}),
        node('u', 0, 270, 'u'),
        node('blend', 300, 90, 'mix', {a: 'red', b: 'blue', weight: 'u'}),
    ],
    base_color: 'blend',
};

export const graphs = {
    ...effects,
    name: 'Shader graph parameters and reusable subgraphs match both hosts',
    setup: root => installEffects(root,
        {shader_graph: reverse},
        {shader_graph: gradient, parameters: {accent: {type: 'color', value: [1, 0, 0, 1]}}}),
};
