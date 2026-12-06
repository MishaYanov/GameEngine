import {validCameraComponentSettings, validCameraProjection} from '../../../../core/editor/editor-components';
import type {Camera, CameraComponentSettings} from '../../../../core/editor/editor.models';
import {cameraFromDraft, cameraSignature, gameCameraDraft} from '../game-settings/camera-draft';
import {cameraComponentDraft, cameraComponentFromDraft, validateCameraLens} from './camera-component-draft';

const fixed: CameraComponentSettings = {
    lens: {vertical_fov: 1.117, near: 0.1, far: 100},
    rig: {mode: 'fixed'},
};

describe('Camera lens authoring', () => {
    it('keeps the original perspective precision and normalizes an explicit default lens', () => {
        const lens = {mode: 'perspective'} as const;
        const input: CameraComponentSettings = {...fixed, lens: {...fixed.lens, projection: lens}};
        expect(validCameraComponentSettings(input)).toBe(true);
        expect(cameraComponentFromDraft(cameraComponentDraft(input), [], input)).toEqual(fixed);
        expect(cameraComponentFromDraft(cameraComponentDraft(fixed), [], fixed)).toEqual(fixed);
    });

    it('retains an orthographic lens for Fixed and Follow and preserves the inactive field of view', () => {
        const lens = {...fixed.lens, projection: {mode: 'orthographic', vertical_height: 7.25} as const};
        const follow: CameraComponentSettings = {lens, rig: {mode: 'follow', settings: {
            target: 'target', offset: [0, 2, 5], look_offset: [0, 0, 0], smoothing_seconds: 0.15,
        }}};
        const draft = cameraComponentDraft(follow);
        expect(validCameraComponentSettings(follow)).toBe(true);
        expect(cameraComponentFromDraft({...draft, lens: {...draft.lens, fovDegrees: 'incomplete'}}, ['target'], follow).lens)
            .toEqual(lens);
        const input: Camera = {position: [0, 2, 5], yaw: 0, pitch: 0, ...lens};
        const rig = gameCameraDraft(input, 'target');
        expect(cameraFromDraft(input, {...rig, mode: 'follow'}, ['target']).projection).toEqual(lens.projection);
        for (const mode of ['orbit', 'first_person'] as const) {
            expect(() => cameraFromDraft(input, {...rig, mode}, ['target'])).toThrow('Set the Camera projection to Perspective');
        }
        expect(cameraSignature(input)).not.toBe(cameraSignature({...input, projection: undefined}));
    });

    it('rejects unrepresentable spans, collapsed depth, and unsupported rig combinations', () => {
        const draft = {...cameraComponentDraft(fixed).lens, projection: 'orthographic' as const};
        for (const verticalHeight of ['0', '-1', '1e-500', '1e-45', '1e-8', '1e40']) {
            expect(validateCameraLens({...draft, verticalHeight}, 'fixed', fixed.lens).errors.verticalHeight).toBeTruthy();
        }
        expect(validateCameraLens({...draft, near: '1', far: '1.00000001'}, 'fixed', fixed.lens).errors.far).toBeTruthy();
        for (const mode of ['orbit', 'first_person'] as const) {
            expect(validateCameraLens(draft, mode, fixed.lens).errors.projection).toBeTruthy();
        }
        for (const vertical_height of [0, 1e-50, 1e-45, 1e-8, 1e40, Number.NaN, Infinity]) {
            expect(validCameraProjection({mode: 'orthographic', vertical_height})).toBe(false);
        }
        expect(validCameraProjection({mode: 'unknown'})).toBe(false);
        expect(validCameraProjection({mode: 'perspective', height: 1})).toBe(false);
        expect(validCameraProjection({mode: 'orthographic', vertical_height: 1, height: 1})).toBe(false);
        expect(validCameraProjection({mode: 'orthographic', vertical_height: 2 ** -23})).toBe(true);
        expect(validCameraProjection(null)).toBe(false);
    });
});
