/** Stored in thousandths so the simulation can advance its environment clock using integers. */
export interface EnvironmentScaleAction {
    readonly kind: 'set_environment_scale';
    readonly scale_milli: number;
}

export const ENVIRONMENT_SPEED_ERROR = 'Enter an environment speed from 0 to 1 in steps of 0.001.';

export function validEnvironmentScale(value: unknown): value is number {
    return typeof value === 'number' && Number.isInteger(value) && value >= 0 && value <= 1000;
}
