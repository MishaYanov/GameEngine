import type {EditorSnapshot, ModelAsset} from './editor.models';

export interface GlbPackPreset {
    readonly destination_folder: string;
    readonly name_prefix: string;
}

export interface SavedGlbPackPreset extends GlbPackPreset {
    readonly name: string;
}

export const MAX_SAVED_GLB_PACK_PRESETS = 32;

export function trimGlbPresetName(value: string): string {
    return value.replace(/^\p{White_Space}+|\p{White_Space}+$/gu, '');
}

export function validGlbPackPresetName(name: string): boolean {
    return name.length > 0 && name === trimGlbPresetName(name) && [...name].length <= 64 && !/\p{Cc}/u.test(name);
}

const utf8 = new TextEncoder();

export function glbPackPresetProblem({destination_folder: folder, name_prefix: prefix}: GlbPackPreset): string | null {
    if (folder !== '' && (!/\P{White_Space}/u.test(folder) || utf8.encode(folder).length > 4096 ||
        /[:\\\p{Cc}]/u.test(folder) || folder.split('/').some(segment => !segment || segment === '.' || segment === '..'))) {
        return 'Enter a folder path relative to Assets with forward slashes.';
    }
    if (!/^[A-Za-z0-9_-]{0,32}$/.test(prefix)) return 'Use up to 32 letters, numbers, dashes or underscores in the prefix.';
    return null;
}

export function validSavedGlbPackPresets(value: unknown): value is readonly SavedGlbPackPreset[] {
    if (!Array.isArray(value) || value.length > MAX_SAVED_GLB_PACK_PRESETS) return false;
    const names = new Set<string>();
    for (const item of value) {
        if (!item || typeof item !== 'object') return false;
        const {name, destination_folder, name_prefix} = item as Record<string, unknown>;
        if (typeof name !== 'string' || !validGlbPackPresetName(name) || typeof destination_folder !== 'string' ||
            typeof name_prefix !== 'string' || glbPackPresetProblem({destination_folder, name_prefix})) return false;
        const key = name.toLowerCase();
        if (names.has(key)) return false;
        names.add(key);
    }
    return true;
}

export interface GlbPackFileReview {
    readonly source_name: string;
    readonly destination_path: string;
    readonly bytes: number | null;
    readonly mesh_count: number | null;
    readonly error: string | null;
}

export interface GlbPackReview {
    readonly review_id: string | null;
    readonly files: readonly GlbPackFileReview[];
}

export interface GlbPackImportResult {
    readonly operation_id: string;
    readonly assets: readonly ModelAsset[];
    readonly snapshot: EditorSnapshot;
}

export interface GlbReimportReview {
    readonly review_id: string | null;
    readonly files: readonly GlbReimportReviewRow[];
}

export interface GlbReimportReviewRow {
    readonly source_name: string;
    readonly destination_path: string | null;
    readonly error: string | null;
}

export interface GlbReimportResultRow {
    readonly asset_id: string;
    readonly path: string;
    readonly status: 'reimported' | 'failed' | 'skipped';
    readonly error: string | null;
}

export interface GlbReimportResult {
    readonly results: readonly GlbReimportResultRow[];
    readonly retry_id: string | null;
    readonly snapshot: EditorSnapshot;
}

const maximumPackFiles = 16;

function nonemptyText(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0;
}

function validReimportReviewRow(value: unknown): value is GlbReimportReviewRow {
    return !!value && typeof value === 'object' && 'source_name' in value && nonemptyText(value.source_name) &&
        'destination_path' in value && (value.destination_path === null || nonemptyText(value.destination_path)) &&
        'error' in value && (value.error === null || nonemptyText(value.error)) &&
        (value.destination_path !== null || value.error !== null);
}

export function readGlbReimportReview(value: unknown): GlbReimportReview {
    if (value && typeof value === 'object' && 'review_id' in value && 'files' in value) {
        const id = value.review_id, files = value.files;
        if ((id === null || nonemptyText(id)) && Array.isArray(files) && files.length > 0 &&
            files.length <= maximumPackFiles && files.every(validReimportReviewRow) &&
            (id === null ? files.some(row => row.error !== null)
                : files.every(row => row.error === null && row.destination_path !== null))) {
            return {review_id: id, files};
        }
    }
    throw new Error('The editor returned an invalid GLB reimport review.');
}

function validCount(value: unknown): value is number | null {
    return value === null || (typeof value === 'number' && Number.isSafeInteger(value) && value >= 0);
}

function validReviewRow(value: unknown): value is GlbPackFileReview {
    if (!value || typeof value !== 'object') return false;
    const row = value as Record<string, unknown>;
    return typeof row['source_name'] === 'string' && typeof row['destination_path'] === 'string' &&
        validCount(row['bytes']) && validCount(row['mesh_count']) &&
        (row['error'] === null || (typeof row['error'] === 'string' && row['error'].length > 0));
}

export function readGlbPackFiles(value: unknown): readonly string[] | null {
    if (value === null) return null;
    if (!Array.isArray(value) || value.length === 0 || value.length > maximumPackFiles ||
        value.some(name => typeof name !== 'string' || name.length === 0)) {
        throw new Error('The editor returned an invalid GLB pack selection.');
    }
    return value;
}

export function readGlbPackReview(value: unknown): GlbPackReview {
    if (value && typeof value === 'object' && 'review_id' in value && 'files' in value) {
        const id = value.review_id, files = value.files;
        if ((id === null || (typeof id === 'string' && id.length > 0)) && Array.isArray(files) &&
            files.length > 0 && files.length <= maximumPackFiles && files.every(validReviewRow) &&
            (id === null ? files.some(row => row.error !== null)
                : files.every(row => row.error === null && row.bytes !== null && row.mesh_count !== null))) {
            return {review_id: id, files};
        }
    }
    throw new Error('The editor returned an invalid GLB pack review.');
}
