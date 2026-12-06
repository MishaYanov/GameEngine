import type {SceneId} from './editor.models';

export const BYTES_PER_MIB = 1024 * 1024;
export const WORLD_RESIDENCY_LIMITS = {
    max_resident_cells: 8,
    max_retained_cpu_bytes: 544 * BYTES_PER_MIB,
    max_live_gpu_bytes: 512 * BYTES_PER_MIB,
} as const;

export type WorldResidencyField = keyof typeof WORLD_RESIDENCY_LIMITS;
export type WorldResidency = {readonly world: SceneId} & Readonly<Partial<Record<WorldResidencyField, number | null>>>;

export interface RegionResidencyUsage {
    readonly resident_cells: number;
    readonly retained_cpu_bytes: number;
    readonly live_gpu_bytes: number;
}

export interface RegionBudgetBlock {
    readonly scene_id: SceneId;
    readonly budget: RegionResidencyBudget;
}

export interface RegionResidencyBudget {
    readonly kind: 'cells' | 'cpu_bytes' | 'gpu_bytes';
    readonly required: number;
    readonly limit: number;
}

export function validWorldResidencies(value: unknown, regions: unknown): value is readonly WorldResidency[] {
    if (!Array.isArray(value) || value.length > 256) return false;
    if (!value.length) return true;
    if (!Array.isArray(regions) || regions.length > 256) return false;
    const worlds = new Set(regions.flatMap(region => record(region) && typeof region['world'] === 'string' ? [region['world']] : []));
    const used = new Set<string>();
    return value.every((setting: unknown) => {
        if (!record(setting) || Object.keys(setting).some(key => key !== 'world' && !Object.hasOwn(WORLD_RESIDENCY_LIMITS, key))) return false;
        const world = setting['world'];
        if (typeof world !== 'string' || !worlds.has(world) || used.has(world)) return false;
        used.add(world);
        return Object.entries(WORLD_RESIDENCY_LIMITS).every(([key, cap]) => {
            const limit = setting[key];
            return limit == null || (typeof limit === 'number' && Number.isSafeInteger(limit) && limit >= 1 && limit <= cap);
        });
    });
}

export function formatResidencyBytes(bytes: number): string {
    return bytes < BYTES_PER_MIB && bytes > 0 ? `${bytes.toLocaleString()} bytes` : `${(bytes / BYTES_PER_MIB).toFixed(2)} MiB`;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}
