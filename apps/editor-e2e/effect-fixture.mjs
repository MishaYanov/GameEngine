import {readFile} from 'node:fs/promises';
import {join} from 'node:path';
import {readProbe} from './material-fixture.mjs';
import {bindDefinitions} from './reflection-fixture.mjs';

export const reverse = {version: 1, expressions: [{op: 'base'}, {op: 'invert', input: 0}], base_color: 1};
export const gradient = {version: 1, expressions: [
    {op: 'color', value: [1, 0, 0]}, {op: 'color', value: [0, 0, 1]},
    {op: 'u'}, {op: 'mix', a: 0, b: 1, weight: 2},
], base_color: 3};

export async function installEffects(root, target, control) {
    const data = JSON.parse(await readFile(join(root, 'assets/scenes/materials.json'), 'utf8'));
    await bindDefinitions(root, data, {target, control});
}

function sample(frame) {
    return [-2.5, -.7, .4, 2.8].map(x => readProbe(frame, [x, 4.2, 1], 2).mean);
}

export const effects = {
    name: 'Two custom surface programs render on unchanged Editor and exported Player binaries',
    setup: root => installEffects(root, {effect: reverse}, {effect: gradient}), sample,
    matches(frame) {
        if (frame.width < 320 || frame.height < 240) return false;
        const [cyan, yellow, red, blue] = sample(frame);
        return Math.min(cyan[1], cyan[2]) > cyan[0] + 55 &&
            Math.min(yellow[0], yellow[1]) > yellow[2] + 45 &&
            red[0] > red[2] + 70 && blue[2] > blue[0] + 70 && red[1] < 10 && blue[1] < 10;
    },
};

/** No machine, input, water or animation keeps this scene ticking. */
export const clockEffect = {
    name: 'A time input advances in an otherwise idle scene in both hosts',
    async setup(root) {
        const data = JSON.parse(await readFile(join(root, 'assets/scenes/materials.json'), 'utf8'));
        data.entities = data.entities.filter(e => e.key === 'target' || e.key === 'control');
        const effect = {version: 1, expressions: [
            {op: 'color', value: [0, 0, 1]}, {op: 'color', value: [1, 0, 0]},
            {op: 'time'}, {op: 'float', value: 2}, {op: 'multiply', a: 2, b: 3},
            {op: 'mix', a: 0, b: 1, weight: 4},
        ], base_color: 5};
        await bindDefinitions(root, data, {target: {effect}});
    },
    sample: frame => [readProbe(frame, [-1.6, 4.2, 1], 3).mean],
    matches(frame) {
        if (frame.width < 320 || frame.height < 240) return false;
        const [[r, g, b]] = clockEffect.sample(frame);
        return r > 200 && g <= 3 && b <= 3;
    },
};
