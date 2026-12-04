import {validCameraComponentSettings} from '../../../../core/editor/editor-components';
import {readCameraPreview} from '../../../../core/editor/camera-preview';
import type {Camera, CameraComponentSettings} from '../../../../core/editor/editor.models';
import {cameraComponentDraft, cameraComponentFromDraft} from '../components/camera-component-draft';
import {cameraFromDraft, cameraSignature, gameCameraDraft} from './camera-draft';
import {firstPersonDraft, firstPersonFromDraft} from './first-person-camera';

describe('first-person camera authoring', () => {
    const targets = ['player'];
    const lens = {vertical_fov: 1.117, near: 0.05, far: 3500};
    const settings = firstPersonFromDraft(firstPersonDraft(null, 'player'), targets);

    it('preserves camera object and main camera settings when reopening the inspector', () => {
        const object: CameraComponentSettings = {lens, rig: {mode: 'first_person', settings}};
        expect(validCameraComponentSettings(object)).toBe(true);
        expect(cameraComponentFromDraft(cameraComponentDraft(object), targets, object)).toEqual(object);
        const camera: Camera = {...lens, position: [0, 0.72, 0], yaw: 0, pitch: 0, first_person: settings};
        const edit = gameCameraDraft(camera);
        expect(cameraSignature(cameraFromDraft(camera, edit, targets))).toBe(cameraSignature(camera));
        expect(cameraFromDraft(camera, {...edit, mode: 'fixed'}, targets).first_person).toBeUndefined();
    });

    it('supports a still head and rejects invalid stride, pitch and target settings', () => {
        const edit = firstPersonDraft(settings);
        expect(firstPersonFromDraft({...edit, bobHeight: '0', bobSway: '0'}, targets).bob_height).toBe(0);
        for (const change of [{strideLength: '0'}, {stepSeconds: '-0.1'}, {bobHeight: '1'}, {target: 'missing'}, {pitchDegrees: '89'}]) {
            expect(() => firstPersonFromDraft({...edit, ...change}, targets)).toThrow();
        }
    });

    it('accepts mouse-look preview samples with zero camera arm and no blocker', () => {
        const reply = {mode: 'first_person', token: 'p', workspace_generation: 1, scene_id: 'castle', revision: 2,
            sample: 3, effective_distance: 0, required_probe_radius: 0, target_lost: false, blocker: null};
        expect(readCameraPreview(reply)).toEqual(reply);
        expect(() => readCameraPreview({...reply, effective_distance: 0.25})).toThrow();
    });
});
