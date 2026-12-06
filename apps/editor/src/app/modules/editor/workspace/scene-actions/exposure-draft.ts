import {parseF32} from '../../../../core/editor/authoring-number';
import type {SceneExposure} from '../../../../core/editor/lighting.models';

export interface ExposureDraft {
    mode: 'legacy' | 'manual' | 'adaptive';
    compensationEv: string;
    minimumEv: string;
    maximumEv: string;
    brightenSeconds: string;
    darkenSeconds: string;
}

export function exposureDraft(value?: SceneExposure): ExposureDraft {
    const adaptive = value?.mode === 'adaptive' ? value : null;
    return {
        mode: value?.mode ?? 'legacy',
        compensationEv: String(value && value.mode !== 'legacy' ? value.compensation_ev : 0),
        minimumEv: String(adaptive?.min_ev ?? -6), maximumEv: String(adaptive?.max_ev ?? 6),
        brightenSeconds: String(adaptive?.brighten_seconds ?? 1), darkenSeconds: String(adaptive?.darken_seconds ?? 0.5),
    };
}

export function exposureValues(draft: ExposureDraft): SceneExposure {
    if (draft.mode === 'legacy') return {mode: draft.mode};
    const compensationEv = exposureNumber(draft.compensationEv, 'Exposure compensation (EV)', -8, 8);
    if (draft.mode === 'manual') return {mode: draft.mode, compensation_ev: compensationEv};
    const minimumEv = exposureNumber(draft.minimumEv, 'Minimum exposure (EV)', -8, 8);
    const maximumEv = exposureNumber(draft.maximumEv, 'Maximum exposure (EV)', -8, 8);
    if (minimumEv > maximumEv) throw new Error('Minimum exposure must be at most the maximum exposure.');
    return {
        mode: draft.mode,
        compensation_ev: compensationEv, min_ev: minimumEv, max_ev: maximumEv,
        brighten_seconds: exposureNumber(draft.brightenSeconds, 'Brightening time (seconds)', 0.05, 10),
        darken_seconds: exposureNumber(draft.darkenSeconds, 'Darkening time (seconds)', 0.05, 10),
    };
}

function exposureNumber(raw: string, label: string, min: number, max: number): number {
    const value = parseF32(raw);
    if (value === null || value < min || value > max) throw new Error(`${label} must be from ${min} to ${max}.`);
    return value;
}
