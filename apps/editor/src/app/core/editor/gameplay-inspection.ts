import {validGameplayKey} from './ui-document.models';

export interface GameplayInspection {
    readonly active: boolean;
    readonly run_id: string | null;
    readonly values: Readonly<Record<string, number>>;
    readonly reload_state: 'idle' | 'compiling' | 'applied' | 'error';
    readonly reload_count: number;
    readonly reload_error: string | null;
}

export function readGameplayInspection(input: unknown): GameplayInspection {
    const data = input as Partial<GameplayInspection> | null;
    const values = data?.values;
    if (!data || typeof data.active !== 'boolean' ||
        !(data.run_id === null || typeof data.run_id === 'string') ||
        !(data.reload_error === null || typeof data.reload_error === 'string') ||
        !Number.isSafeInteger(data.reload_count) || (data.reload_count ?? -1) < 0 ||
        !['idle', 'compiling', 'applied', 'error'].includes(data.reload_state ?? '') ||
        !values || typeof values !== 'object' || Array.isArray(values) || Object.keys(values).length > 128 ||
        !Object.entries(values).every(([key, value]) => validGameplayKey(key) &&
            Number.isInteger(value) && value >= -2147483648 && value <= 2147483647)) {
        throw new Error('The Editor returned invalid gameplay inspection data.');
    }
    return data as GameplayInspection;
}
