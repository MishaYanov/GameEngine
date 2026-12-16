import {type MaterialEffect, readMaterialEffect} from '../../../../core/editor/material-effect.models';

export const UV_BLEND: MaterialEffect = {
    version: 1,
    expressions: [
        {op: 'color', value: [0.02, 0.16, 0.85]},
        {op: 'color', value: [1, 0.38, 0.08]},
        {op: 'u'},
        {op: 'mix', a: 0, b: 1, weight: 2},
    ],
    base_color: 3,
};

export const INVERT_BASE: MaterialEffect = {
    version: 1, expressions: [{op: 'base'}, {op: 'invert', input: 0}], base_color: 1,
};

export function formatEffect(effect: MaterialEffect | undefined): string | null {
    return effect ? JSON.stringify(effect, null, 2) : null;
}

export function parseEffectSource(text: string): MaterialEffect {
    if (text.length > 65536 || new TextEncoder().encode(text).length > 65536)
        throw new Error('Effect source exceeds 64 KiB.');
    let decoded: unknown;
    try {
        decoded = JSON.parse(text);
    } catch (cause) {
        throw new Error('Invalid effect JSON. ' + (cause instanceof Error ? cause.message : String(cause)));
    }
    return readMaterialEffect(decoded);
}
