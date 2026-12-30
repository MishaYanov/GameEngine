import {validGameplayKey} from './ui-document.models';

export interface GameplayInspection {
    readonly active: boolean;
    readonly run_id: string | null;
    readonly values: Readonly<Record<string, number>>;
    readonly runtime?: Readonly<Record<string, number>>;
    readonly variables?: Readonly<Record<string, string>>;
    readonly budget?: readonly [number, number] | null;
    readonly controls_captured?: boolean;
    readonly time_scale?: number;
    readonly recent_events?: readonly {name: string; position: readonly number[]; value: number}[];
    readonly reload_state: 'idle' | 'compiling' | 'applied' | 'error';
    readonly reload_count: number;
    readonly reload_error: string | null;
}

function integer(value: number): boolean {
    return Number.isInteger(value) && value >= -2147483648 && value <= 2147483647;
}

export function readGameplayInspection(input: unknown): GameplayInspection {
    const data = input as Partial<GameplayInspection> | null;
    const values = data?.values;
    if (!data || typeof data.active !== 'boolean' ||
        !(data.run_id === null || typeof data.run_id === 'string') ||
        !(data.reload_error === null || typeof data.reload_error === 'string') ||
        !Number.isSafeInteger(data.reload_count) || (data.reload_count ?? -1) < 0 ||
        !['idle', 'compiling', 'applied', 'error'].includes(data.reload_state ?? '') ||
        (data.budget != null && (!Array.isArray(data.budget) || data.budget.length !== 2 ||
            !data.budget.every(Number.isSafeInteger) || data.budget[0] < 0 || data.budget[0] > data.budget[1] || data.budget[1] <= 0)) ||
        (data.controls_captured !== undefined && typeof data.controls_captured !== 'boolean') ||
        (data.time_scale !== undefined && (!Number.isFinite(data.time_scale) || data.time_scale < 0.05 || data.time_scale > 1)) ||
        (data.variables !== undefined && (!data.variables || typeof data.variables !== 'object' || Array.isArray(data.variables) ||
            Object.keys(data.variables).length > 32 || !Object.entries(data.variables).every(([key, value]) =>
                validGameplayKey(key) && typeof value === 'string' && value.length <= 2048))) ||
        (data.runtime !== undefined && (!data.runtime || typeof data.runtime !== 'object' || Array.isArray(data.runtime) ||
            Object.keys(data.runtime).length > 64 || !Object.entries(data.runtime).every(([key, value]) =>
                validGameplayKey(key) && integer(value)))) ||
        (data.recent_events !== undefined && (!Array.isArray(data.recent_events) || data.recent_events.length > 16 ||
            !data.recent_events.every(event => event && typeof event.name === 'string' && validGameplayKey(event.name) &&
                integer(event.value) && Array.isArray(event.position) && event.position.length === 3 &&
                event.position.every(Number.isFinite)))) ||
        !values || typeof values !== 'object' || Array.isArray(values) || Object.keys(values).length > 128 ||
        !Object.entries(values).every(([key, value]) => validGameplayKey(key) &&
            Number.isInteger(value) && value >= -2147483648 && value <= 2147483647)) {
        throw new Error('The Editor returned invalid gameplay inspection data.');
    }
    return data as GameplayInspection;
}
