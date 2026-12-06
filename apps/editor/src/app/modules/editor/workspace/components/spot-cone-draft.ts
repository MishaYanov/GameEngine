import {parseF32} from '../../../../core/editor/authoring-number';
import type {SpotCone} from '../../../../core/editor/lighting.models';

export interface SpotConeDraft {
    innerDegrees: string;
    outerDegrees: string;
}

export function spotConeDraft(value?: SpotCone | null): SpotConeDraft {
    return {innerDegrees: String(value?.inner_degrees ?? 20), outerDegrees: String(value?.outer_degrees ?? 35)};
}

export function spotConeValues(draft: SpotConeDraft): SpotCone {
    const outerDegrees = parseF32(draft.outerDegrees);
    const innerDegrees = parseF32(draft.innerDegrees);
    if (outerDegrees === null || outerDegrees <= 0 || Math.fround(outerDegrees) >= 90) {
        throw new Error('Outer half-angle must be greater than 0 and less than 90 degrees.');
    }
    if (innerDegrees === null || innerDegrees < 0 || innerDegrees > outerDegrees) {
        throw new Error('Inner half-angle must be at least 0 and at most the outer half-angle.');
    }
    return {inner_degrees: innerDegrees, outer_degrees: outerDegrees};
}
