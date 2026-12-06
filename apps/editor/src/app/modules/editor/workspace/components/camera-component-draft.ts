import {parseF32} from '../../../../core/editor/authoring-number';
import {validCameraProjection} from '../../../../core/editor/editor-components';
import type {Camera, CameraComponentSettings} from '../../../../core/editor/editor.models';
import {cameraFromDraft, gameCameraDraft, type GameCameraDraft} from '../game-settings/camera-draft';

type CameraLens = CameraComponentSettings['lens'];

export interface CameraLensDraft {
    readonly projection: 'perspective' | 'orthographic';
    readonly fovDegrees: string;
    readonly verticalHeight: string;
    readonly near: string;
    readonly far: string;
}

export interface CameraComponentDraft {
    readonly lens: CameraLensDraft;
    readonly rig: GameCameraDraft;
}

const CAMERA_POSITION = {position: [0, 0, 0], yaw: 0, pitch: 0} as const;
const DEFAULT_LENS = {vertical_fov: Math.PI / 3, near: 0.1, far: 1000} satisfies CameraLens;
const DEFAULT_ORTHOGRAPHIC_HEIGHT = 10;

export function cameraComponentDraft(settings?: CameraComponentSettings): CameraComponentDraft {
    const lens = settings?.lens ?? DEFAULT_LENS;
    const projection = settings?.lens.projection;
    return {
        lens: {
            projection: projection?.mode ?? 'perspective',
            fovDegrees: fovText(lens.vertical_fov),
            verticalHeight: String(projection?.mode === 'orthographic' ? projection.vertical_height : DEFAULT_ORTHOGRAPHIC_HEIGHT),
            near: String(lens.near), far: String(lens.far),
        },
        rig: gameCameraDraft(cameraProjection(lens, settings?.rig)),
    };
}

export function validateCameraLens(
    draft: CameraLensDraft, rig: GameCameraDraft['mode'], original?: CameraLens,
): {readonly lens: CameraLens | null; readonly errors: Readonly<Partial<Record<keyof CameraLensDraft, string>>>} {
    const orthographic = draft.projection === 'orthographic';
    const degrees = orthographic ? null : parseF32(draft.fovDegrees);
    const originalFov = original?.vertical_fov ?? DEFAULT_LENS.vertical_fov;
    const verticalFov = orthographic || (original && draft.fovDegrees === fovText(originalFov))
        ? originalFov : degrees === null ? null : Math.fround(degrees * Math.PI / 180);
    const height = orthographic ? parseF32(draft.verticalHeight) : null;
    const projection = height === null ? null : {mode: 'orthographic', vertical_height: height} as const;
    const near = parseF32(draft.near);
    const far = parseF32(draft.far);
    const errors: Partial<Record<keyof CameraLensDraft, string>> = {};
    if (orthographic && rig !== 'fixed' && rig !== 'follow') {
        errors.projection = 'Orbit and First Person cameras require Perspective.';
    }
    if (orthographic && (!projection || !validCameraProjection(projection))) {
        errors.verticalHeight = 'Enter a positive, representable vertical height.';
    }
    if (verticalFov === null || verticalFov <= 0 || verticalFov >= Math.PI) {
        errors.fovDegrees = 'Enter a vertical field of view between 0° and 180°.';
    }
    if (near === null || near <= 0) errors.near = 'Near clip must be greater than zero.';
    if (far === null || far <= 0 || (near !== null && Math.fround(far) <= Math.fround(near))) {
        errors.far = 'Far clip must be greater than near clip.';
    }
    const lens = verticalFov !== null && near !== null && far !== null && !Object.keys(errors).length
        ? {vertical_fov: verticalFov, near, far,
            ...(projection ? {projection} : {}),
        } : null;
    return {lens, errors};
}

export function cameraComponentFromDraft(
    draft: CameraComponentDraft, targets: readonly string[], original?: CameraComponentSettings,
): CameraComponentSettings {
    const {lens, errors} = validateCameraLens(draft.lens, draft.rig.mode, original?.lens);
    if (!lens) throw new Error(Object.values(errors)[0] ?? 'Enter a valid camera lens.');
    const camera = cameraFromDraft(cameraProjection(lens), draft.rig, targets);
    if (camera.first_person) return {lens, rig: {mode: 'first_person', settings: camera.first_person}};
    if (camera.follow) return {lens, rig: {mode: 'follow', settings: camera.follow}};
    if (camera.orbit) return {lens, rig: {mode: 'orbit', settings: camera.orbit}};
    return {lens, rig: {mode: 'fixed'}};
}

function cameraProjection(lens: CameraLens, rig?: CameraComponentSettings['rig']): Camera {
    return {
        ...CAMERA_POSITION, ...lens,
        follow: rig?.mode === 'follow' ? rig.settings : null,
        first_person: rig?.mode === 'first_person' ? rig.settings : null,
        orbit: rig?.mode === 'orbit' ? rig.settings : null,
    };
}

function fovText(radians: number): string {
    return Number((radians * 180 / Math.PI).toPrecision(8)).toString();
}
