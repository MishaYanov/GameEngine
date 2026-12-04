import {parseF32} from '../../../../core/editor/authoring-number';

export function cameraNumber(raw: string, label: string, low: number, high: number): number {
    const parsed = parseF32(raw);
    const value = parsed === null ? NaN : Math.fround(parsed);
    if (!Number.isFinite(value) || value < Math.fround(low) || value > Math.fround(high)) {
        throw new Error(label + ' must be between ' + low + ' and ' + high + '.');
    }
    return value;
}

export function cameraAngle(raw: string, label: string, low: number, high: number): number {
    const degrees = parseF32(raw);
    if (degrees === null || Math.fround(degrees) < low || Math.fround(degrees) > high) {
        throw new Error(label + ' must be between ' + low + ' and ' + high + ' degrees.');
    }
    return Math.fround(degrees * Math.PI / 180);
}

export function validateCameraTarget(target: string, targets: readonly string[]): void {
    if (new TextEncoder().encode(target).length > 256 ||
        /[\s\u0000-\u001f\u007f-\u009f]/u.test(target) ||
        !targets.includes(target)) {
        throw new Error('Choose a camera target in this scene.');
    }
}
