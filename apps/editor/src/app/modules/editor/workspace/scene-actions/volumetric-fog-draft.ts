import {parseF32} from '../../../../core/editor/authoring-number';
import type {VolumetricFog, VolumetricQuality} from '../../../../core/editor/volumetric-fog.models';
import {skyColorDraft, skyColorFromDraft} from '../components/sky-component-draft';

export interface VolumetricFogDraft {
    mode: 'analytic' | 'volumetric';
    tint: ReturnType<typeof skyColorDraft>;
    quality: VolumetricQuality;
    density: string;
    heightFalloff: string;
    baseHeight: string;
    startDistance: string;
    endDistance: string;
    scatteringIntensity: string;
    phaseAnisotropy: string;
}

const defaultFog: VolumetricFog = {
    tint_linear: [0.75, 0.8, 0.9], density: 0.025, height_falloff: 0.06, base_height: 0,
    start_distance: 0, end_distance: 100, scattering_intensity: 0.8, phase_anisotropy: 0.25, quality: 'low',
};

export function volumetricFogDraft(value?: VolumetricFog | null): VolumetricFogDraft {
    const source = value ?? defaultFog;
    return {
        mode: value ? 'volumetric' : 'analytic', tint: skyColorDraft(source.tint_linear), quality: source.quality,
        density: String(source.density), heightFalloff: String(source.height_falloff), baseHeight: String(source.base_height),
        startDistance: String(source.start_distance), endDistance: String(source.end_distance),
        scatteringIntensity: String(source.scattering_intensity), phaseAnisotropy: String(source.phase_anisotropy),
    };
}

export function volumetricFogFromDraft(draft: VolumetricFogDraft): VolumetricFog | null {
    if (draft.mode === 'analytic') return null;
    const startDistance = fogValue(draft.startDistance, 'Start distance', 0);
    const endDistance = fogValue(draft.endDistance, 'End distance');
    if (Math.fround(startDistance) >= Math.fround(endDistance)) {
        throw new Error('End distance must be greater than the start distance.');
    }
    return {
        tint_linear: skyColorFromDraft(draft.tint, 'Fog tint'), quality: draft.quality,
        density: fogValue(draft.density, 'Density', 0, 1),
        height_falloff: fogValue(draft.heightFalloff, 'Height falloff', 0, 1),
        base_height: fogValue(draft.baseHeight, 'Base height'),
        start_distance: startDistance, end_distance: endDistance,
        scattering_intensity: fogValue(draft.scatteringIntensity, 'Scattering intensity', 0, 1),
        phase_anisotropy: fogValue(draft.phaseAnisotropy, 'Phase anisotropy', -0.8, 0.8),
    };
}

function fogValue(raw: string, label: string, min = -Infinity, max = Infinity): number {
    const value = parseF32(raw);
    if (value !== null && Math.fround(value) >= Math.fround(min) && Math.fround(value) <= Math.fround(max)) return value;
    if (max !== Infinity) throw new Error(`${label} must be from ${min} to ${max}.`);
    if (min === 0) throw new Error(`${label} must be a finite number of at least zero.`);
    throw new Error(`${label} must be a finite number.`);
}
