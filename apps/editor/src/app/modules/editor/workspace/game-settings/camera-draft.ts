import type {Camera} from '../../../../core/editor/editor.models';
import {cameraDraft as legacyDraft, type CameraDraft as FollowDraft, followFromDraft,} from './follow-camera';
import {orbitDraft, type OrbitDraft, orbitFromDraft} from './orbit-camera';
import {firstPersonDraft, firstPersonFromDraft} from './first-person-camera';

export interface GameCameraDraft {
    mode: 'fixed' | 'follow' | 'orbit' | 'first_person';
    first_person: ReturnType<typeof firstPersonDraft>;
    follow: FollowDraft;
    orbit: OrbitDraft;
}

export function gameCameraDraft(camera: Camera, target = ''): GameCameraDraft {
    return {
        mode: camera.first_person ? 'first_person' : camera.orbit ? 'orbit' : camera.follow ? 'follow' : 'fixed',
        first_person: firstPersonDraft(camera.first_person, target),
        follow: legacyDraft(camera.follow, target),
        orbit: orbitDraft(camera.orbit, target),
    };
}

export function cameraFromDraft(base: Camera, draft: GameCameraDraft,
                                targets: readonly string[]): Camera {
    if (base.projection?.mode === 'orthographic' && (draft.mode === 'first_person' || draft.mode === 'orbit')) {
        throw new Error('Set the Camera projection to Perspective before choosing Orbit or First Person.');
    }
    if (draft.mode === 'first_person') {
        return {...base, orbit: null, follow: null, first_person: firstPersonFromDraft(draft.first_person, targets)};
    }
    const {first_person: _firstPerson, ...pose} = base;
    if (draft.mode === 'fixed') return {...pose, follow: null, orbit: null};
    if (draft.mode === 'follow') {
        return {
            ...pose,
            follow: followFromDraft({...draft.follow, mode: 'follow'}, targets),
            orbit: null,
        };
    }
    return {
        ...pose, follow: null,
        orbit: orbitFromDraft(draft.orbit, base, targets),
    };
}

export function cameraSignature(camera: Camera): string {
    const f = camera.follow, o = camera.orbit;
    const fps = camera.first_person;
    // Rust serializes f32s as short decimal strings. Compare at stored precision,
    // while keeping the full 32 bits of the integer layer mask.
    return JSON.stringify([
        camera.position, camera.yaw, camera.pitch,
        camera.vertical_fov, camera.near, camera.far,
        camera.projection?.mode === 'orthographic' ? camera.projection.vertical_height : null,
        f ? [f.target, f.offset, f.look_offset, f.smoothing_seconds] : null,
        fps ? [fps.target, fps.eye_offset, fps.initial_yaw, fps.initial_pitch, fps.min_pitch, fps.max_pitch,
            fps.step_smoothing_seconds, fps.bob_height, fps.bob_sway, fps.stride_length] : null,
        o ? [o.target, o.pivot_offset, o.initial_yaw, o.initial_pitch, o.initial_distance,
            o.min_distance, o.max_distance, o.min_pitch, o.max_pitch, o.follow_seconds,
            o.recovery_seconds, o.teleport_distance, o.probe_radius, String(o.obstruction_mask)] : null,
    ], (_, value: unknown) => typeof value === 'number' ? Math.fround(value) : value);
}
