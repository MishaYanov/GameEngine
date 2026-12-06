import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import type {MeshLodChain, MeshLodVariant, MeshVisibilitySettings, VisibilityMesh} from '../../../../core/editor/mesh-visibility.models';

export const maximumVisibilityEntries = 128;
export const maximumLodLevels = 3;
export const maximumLodImportBytes = 128 * 1024;

export function meshKey(mesh: VisibilityMesh): string {
    return `${mesh.model}:${mesh.mesh}`;
}

export function lodVariants(baseKey: string, levels: readonly {key: string; height: number | null}[],
                            meshes: ReadonlyMap<string, VisibilityMesh>): MeshLodVariant[] {
    const seen = new Set([baseKey]);
    let previous = Infinity;
    return levels.map(({key, height}) => {
        const source = meshes.get(key);
        if (!source || seen.has(key)) throw new Error('Choose a different cataloged mesh for every LOD level.');
        const rounded = height === null ? NaN : Math.fround(height);
        if (height === null || !Number.isFinite(rounded) || rounded < 4 || rounded > 8192 || rounded >= previous) {
            throw new Error('Enter strictly decreasing projected heights from 4 to 8192 pixels.');
        }
        seen.add(key);
        previous = rounded;
        return {source, below_height_px: height};
    });
}

export function importLodChains(text: string, baseline: MeshVisibilitySettings, meshes: ReadonlyMap<string, VisibilityMesh>):
    {count: number; settings: MeshVisibilitySettings} {
    if (text.length > maximumLodImportBytes || new TextEncoder().encode(text).byteLength > maximumLodImportBytes) {
        throw new Error('LOD import JSON must fit within 128 KiB.');
    }
    let document: unknown;
    try {
        document = JSON.parse(text);
    } catch {
        throw new Error('Enter valid LOD chain JSON.');
    }
    if (!objectWithFields(document, ['mesh_lods']) || !Array.isArray(document['mesh_lods'])) {
        throw new Error('LOD import JSON needs a mesh_lods array.');
    }
    const entries = document['mesh_lods'];
    if (entries.length === 0 || entries.length > maximumVisibilityEntries) {
        throw new Error('Import between 1 and 128 LOD chains.');
    }
    const chains = new Map((baseline.mesh_lods ?? []).map(chain => [meshKey(chain.base), chain]));
    const imported = new Set<string>();
    entries.forEach((entry: unknown, index: number) => {
        try {
            const chain = readChain(entry, meshes);
            const key = meshKey(chain.base);
            if (imported.has(key)) throw new Error('A base mesh can only appear once in the import.');
            imported.add(key);
            chains.set(key, chain);
        } catch (error) {
            if (!(error instanceof Error)) throw error;
            throw new Error(`Chain ${index + 1}. ${error.message}`);
        }
    });
    if (chains.size > maximumVisibilityEntries) throw new Error('The updated project would exceed 128 LOD chains.');
    return {count: imported.size, settings: {...baseline, mesh_lods: [...chains.values()]}};
}

function readChain(entry: unknown, meshes: ReadonlyMap<string, VisibilityMesh>): MeshLodChain {
    if (!objectWithFields(entry, ['base', 'variants']) || !Array.isArray(entry['variants']) ||
        entry['variants'].length < 1 || entry['variants'].length > maximumLodLevels) {
        throw new Error('Provide a base mesh and one to three variants.');
    }
    const key = readMeshKey(entry['base']);
    const base = meshes.get(key);
    if (!base) throw new Error('The base mesh is unavailable in this project catalog.');
    const levels = entry['variants'].map((variant: unknown) => {
        if (!objectWithFields(variant, ['source', 'below_height_px']) || typeof variant['below_height_px'] !== 'number') {
            throw new Error('Each variant needs a source mesh and a numeric below_height_px.');
        }
        return {key: readMeshKey(variant['source']), height: variant['below_height_px']};
    });
    return {base, variants: lodVariants(key, levels, meshes)};
}

function readMeshKey(value: unknown): string {
    if (!objectWithFields(value, ['model', 'mesh']) || !validCatalogAssetId(value['model']) ||
        !validCatalogAssetId(value['mesh'])) {
        throw new Error('Use a canonical catalog model ID and mesh ID.');
    }
    return meshKey({model: value['model'], mesh: value['mesh']});
}

function objectWithFields(value: unknown, fields: readonly string[]): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value) &&
        Object.keys(value).length === fields.length && fields.every(field => Object.hasOwn(value, field));
}
