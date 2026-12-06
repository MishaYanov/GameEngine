import type {SceneId} from './editor.models';

export type PlaytestRecording = 'idle' | 'armed' | 'recording' | 'limit_reached' | 'ready' | 'interrupted';

export interface PlaytestIdentity {
    readonly entry_scene_id: SceneId;
    readonly entry_scene_path: string;
    readonly playable_fingerprint: string;
    readonly fixed_hz: number;
}

export interface PlaytestScene {
    readonly scene_id: SceneId;
    readonly scene_generation: number;
    readonly entry_tick: number;
}

export interface PlaytestCheckpoint {
    readonly name: string;
    readonly scene_id: SceneId;
    readonly scene_generation: number;
    readonly tick: number;
}

export interface PlaytestRouteSummary {
    readonly identity: PlaytestIdentity;
    readonly end: 'complete' | 'limit_reached';
    readonly elapsed_ticks: number;
    readonly sampled_ticks: number;
    readonly idle_ticks: number;
    readonly position_samples: number;
    readonly scenes: readonly PlaytestScene[];
    readonly checkpoints: readonly PlaytestCheckpoint[];
}

export interface PlaytestComparison {
    readonly baseline: PlaytestRouteSummary;
    readonly revised: PlaytestRouteSummary;
    readonly same_identity: boolean;
    readonly same_checkpoint_order: boolean;
    readonly elapsed_seconds_delta: number;
    readonly idle_seconds_delta: number;
}

export interface PlaytestStatus {
    readonly recording: PlaytestRecording;
    readonly replaying: boolean;
    readonly result?: PlaytestRouteSummary | null;
    readonly error?: string | null;
}

const maxRecords = 4_096;
const maxTicks = 100_000;
const utf8 = new TextEncoder();
const recordingStates = new Set<unknown>(['idle', 'armed', 'recording', 'limit_reached', 'ready', 'interrupted']);

export function readPlaytestStatus(value: unknown): PlaytestStatus {
    if (record(value) && recordingStates.has(value['recording']) && typeof value['replaying'] === 'boolean' &&
        (value['error'] == null || typeof value['error'] === 'string') &&
        (value['result'] == null || isSummary(value['result']))) return value as unknown as PlaytestStatus;
    throw new Error('The editor returned an invalid playtest status.');
}

export function readPlaytestSummary(value: unknown): PlaytestRouteSummary | null {
    if (value === null || isSummary(value)) return value;
    throw new Error('The editor returned an invalid playtest route summary.');
}

export function readPlaytestComparison(value: unknown): PlaytestComparison | null {
    if (value === null) return null;
    if (record(value) && Object.keys(value).length === 6 && isSummary(value['baseline']) && isSummary(value['revised']) &&
        typeof value['same_identity'] === 'boolean' && typeof value['same_checkpoint_order'] === 'boolean' &&
        Number.isFinite(value['elapsed_seconds_delta']) && Number.isFinite(value['idle_seconds_delta'])) {
        return value as unknown as PlaytestComparison;
    }
    throw new Error('The editor returned an invalid playtest comparison.');
}

export function readPlaytestOpen(value: unknown): boolean | null {
    if (value === true || value === null) return value;
    throw new Error('The editor returned an invalid playtest replay response.');
}

function isSummary(value: unknown): value is PlaytestRouteSummary {
    if (!record(value) || Object.keys(value).length !== 8 || !isIdentity(value['identity']) ||
        (value['end'] !== 'complete' && value['end'] !== 'limit_reached')) return false;
    const elapsed = value['elapsed_ticks'];
    const sampled = value['sampled_ticks'];
    const scenes = value['scenes'];
    const checkpoints = value['checkpoints'];
    if (!integer(elapsed, maxTicks) || !integer(sampled, elapsed) || !integer(value['idle_ticks'], sampled) ||
        !integer(value['position_samples'], maxRecords) || !Array.isArray(scenes) || scenes.length === 0 ||
        !Array.isArray(checkpoints) || scenes.length + checkpoints.length + value['position_samples'] > maxRecords + 1) return false;

    const byGeneration = new Map<number, string>();
    let latestEntry = 0;
    let latestGeneration = -1;
    for (const scene of scenes) {
        if (!record(scene) || Object.keys(scene).length !== 3 || !sceneId(scene['scene_id']) ||
            !integer(scene['scene_generation']) || scene['scene_generation'] <= latestGeneration ||
            !integer(scene['entry_tick'], elapsed) || scene['entry_tick'] < latestEntry) return false;
        if (latestGeneration === -1 && (scene['entry_tick'] !== 0 || scene['scene_generation'] !== 0 ||
            scene['scene_id'] !== value['identity'].entry_scene_id)) return false;
        latestGeneration = scene['scene_generation'];
        latestEntry = scene['entry_tick'];
        byGeneration.set(latestGeneration, scene['scene_id']);
    }
    let latestCheckpoint = 0;
    return checkpoints.every((checkpoint: unknown) => {
        if (!record(checkpoint) || Object.keys(checkpoint).length !== 4 || typeof checkpoint['name'] !== 'string' ||
            !/^[A-Za-z0-9_-]{1,64}$/.test(checkpoint['name']) || !integer(checkpoint['scene_generation']) ||
            !sceneId(checkpoint['scene_id']) || byGeneration.get(checkpoint['scene_generation']) !== checkpoint['scene_id'] ||
            !integer(checkpoint['tick'], elapsed) || checkpoint['tick'] < latestCheckpoint) return false;
        latestCheckpoint = checkpoint['tick'];
        return true;
    });
}

function isIdentity(value: unknown): value is PlaytestIdentity {
    if (!record(value) || Object.keys(value).length !== 4 || !sceneId(value['entry_scene_id']) ||
        !integer(value['fixed_hz'], 1000) || value['fixed_hz'] === 0 || typeof value['playable_fingerprint'] !== 'string' ||
        !/^[0-9a-f]{64}$/.test(value['playable_fingerprint'])) return false;
    const path = value['entry_scene_path'];
    return typeof path === 'string' && path.length <= 4096 && utf8.encode(path).length <= 4096 &&
        !/[:\\\p{Cc}]/u.test(path) && path.toLowerCase().endsWith('.json') &&
        path.split('/').every(part => part !== '' && part !== '.' && part !== '..');
}

function sceneId(value: unknown): value is SceneId {
    return typeof value === 'string' && value.length >= 1 && value.length <= 256 &&
        utf8.encode(value).length <= 256 && !/[\p{White_Space}\p{Cc}]/u.test(value);
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function integer(value: unknown, max = Number.MAX_SAFE_INTEGER): value is number {
    return typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= max;
}
