import type {FirstPersonCamera} from '../../../../core/editor/editor.models';
import {cameraAngle, cameraNumber, validateCameraTarget} from './camera-values';

export function firstPersonDraft(camera?: FirstPersonCamera | null, target = '') {
    const degrees = (radians: number) => String(radians * 180 / Math.PI);
    const [x, y, z] = camera?.eye_offset ?? [0, 0.72, 0];
    return {
        target: camera?.target ?? target,
        eye: {x: String(x), y: String(y), z: String(z)},
        yawDegrees: degrees(camera?.initial_yaw ?? 0),
        pitchDegrees: degrees(camera?.initial_pitch ?? 0),
        minimumPitchDegrees: degrees(camera?.min_pitch ?? -85 * Math.PI / 180),
        maximumPitchDegrees: degrees(camera?.max_pitch ?? 85 * Math.PI / 180),
        stepSeconds: String(camera?.step_smoothing_seconds ?? 0.11),
        bobHeight: String(camera?.bob_height ?? 0.025),
        bobSway: String(camera?.bob_sway ?? 0.012),
        strideLength: String(camera?.stride_length ?? 1.65),
    };
}

export function firstPersonFromDraft(draft: ReturnType<typeof firstPersonDraft>, targets: readonly string[]): FirstPersonCamera {
    validateCameraTarget(draft.target, targets);
    const minPitch = cameraAngle(draft.minimumPitchDegrees, 'Minimum pitch', -89, 89);
    const maxPitch = cameraAngle(draft.maximumPitchDegrees, 'Maximum pitch', -89, 89);
    const pitch = cameraAngle(draft.pitchDegrees, 'Initial pitch', -89, 89);
    if (minPitch >= maxPitch || pitch < minPitch || pitch > maxPitch) {
        throw new Error('Initial pitch must lie inside distinct pitch limits.');
    }
    return {
        target: draft.target,
        eye_offset: [
            cameraNumber(draft.eye.x, 'Eye offset X', -100, 100),
            cameraNumber(draft.eye.y, 'Eye offset Y', -100, 100),
            cameraNumber(draft.eye.z, 'Eye offset Z', -100, 100),
        ],
        initial_yaw: cameraAngle(draft.yawDegrees, 'Initial yaw', -180, 180),
        initial_pitch: pitch, min_pitch: minPitch, max_pitch: maxPitch,
        step_smoothing_seconds: cameraNumber(draft.stepSeconds, 'Stair smoothing', 0, 1),
        bob_height: cameraNumber(draft.bobHeight, 'Vertical head movement', 0, 0.15),
        bob_sway: cameraNumber(draft.bobSway, 'Side-to-side head movement', 0, 0.15),
        stride_length: cameraNumber(draft.strideLength, 'Stride length', 0.1, 4),
    };
}
