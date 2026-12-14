import type {EntityKey, SceneId, Vec2, Vec3} from './editor.models';

export type RigidBodyType = 'fixed' | 'dynamic' | 'kinematic';

export interface RigidBodySettings {
    readonly body_type: RigidBodyType;
    readonly mass: number;
    readonly gravity_scale: number;
    readonly friction: number;
    readonly restitution: number;
    readonly linear_damping: number;
    readonly angular_damping: number;
    readonly initial_linear_velocity: Vec3;
    readonly initial_angular_velocity: Vec3;
    readonly continuous_collision: boolean;
}

export interface SceneRigidBody {
    readonly entity: EntityKey;
    readonly settings: RigidBodySettings;
}

export interface RigidBodyHinge {
    readonly body1: EntityKey;
    readonly body2: EntityKey;
    readonly local_anchor1: Vec3;
    readonly local_anchor2: Vec3;
    readonly local_axis: Vec3;
    readonly limits: Vec2 | null;
    readonly motor: {
        readonly target_angle: number;
        readonly stiffness: number;
        readonly damping: number;
        readonly max_force: number;
    } | null;
}

export interface RigidBodyScene {
    readonly scene_id: SceneId;
    readonly gravity: Vec3;
    readonly bodies: readonly SceneRigidBody[];
    readonly hinges?: readonly RigidBodyHinge[];
}

// Defaults and numeric limits match engine-core RigidBodySettings.
export const rigidBodyDefaults: RigidBodySettings = {
    body_type: 'dynamic',
    mass: 1,
    gravity_scale: 1,
    friction: 0.6,
    restitution: 0,
    linear_damping: 0,
    angular_damping: 0,
    initial_linear_velocity: [0, 0, 0],
    initial_angular_velocity: [0, 0, 0],
    continuous_collision: false,
};

export const rigidBodyRanges = {
    mass: [0.001, 100_000],
    gravity_scale: [-10, 10],
    friction: [0, 4],
    restitution: [0, 1],
    linear_damping: [0, 100],
    angular_damping: [0, 100],
} as const;

export type RigidBodyNumber = keyof typeof rigidBodyRanges;

export function isRigidBodyType(value: unknown): value is RigidBodyType {
    return value === 'fixed' || value === 'dynamic' || value === 'kinematic';
}

export function validRigidBodyNumber(field: RigidBodyNumber, value: unknown): value is number {
    if (typeof value !== 'number') return false;
    const [min, max] = rigidBodyRanges[field];
    const rounded = Math.fround(value);
    return rounded >= Math.fround(min) && rounded <= Math.fround(max);
}

function record(value: unknown): value is Record<string, unknown> {
    return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function vector(value: unknown, axes: number): boolean {
    return Array.isArray(value) && value.length === axes && value.every(Number.isFinite);
}

function validBody(value: unknown): boolean {
    if (!record(value) || typeof value['entity'] !== 'string' || !record(value['settings'])) return false;
    const settings = value['settings'];
    return isRigidBodyType(settings['body_type']) && typeof settings['continuous_collision'] === 'boolean' &&
        (Object.keys(rigidBodyRanges) as RigidBodyNumber[]).every(key => validRigidBodyNumber(key, settings[key])) &&
        vector(settings['initial_linear_velocity'], 3) && vector(settings['initial_angular_velocity'], 3);
}

function validHinge(value: unknown): boolean {
    if (!record(value)) return false;
    const {body1, body2, local_anchor1, local_anchor2, local_axis, limits, motor} = value;
    return typeof body1 === 'string' && typeof body2 === 'string' && vector(local_anchor1, 3) &&
        vector(local_anchor2, 3) && vector(local_axis, 3) && (limits === null || vector(limits, 2)) &&
        (motor === null || (record(motor) && ['target_angle', 'stiffness', 'damping', 'max_force']
            .every(field => Number.isFinite(motor[field]))));
}

export function validRigidBodyScenes(value: unknown): value is readonly RigidBodyScene[] {
    return Array.isArray(value) && value.length <= 64 && value.every((scene: unknown) => {
        if (!record(scene)) return false;
        const {scene_id, gravity, bodies, hinges} = scene;
        return typeof scene_id === 'string' && vector(gravity, 3) && Array.isArray(bodies) &&
            bodies.length > 0 && bodies.length <= 128 && bodies.every(validBody) &&
            (hinges === undefined || (Array.isArray(hinges) && hinges.length <= 128 && hinges.every(validHinge)));
    });
}
