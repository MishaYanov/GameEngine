import {parseF32} from '../../../../core/editor/authoring-number';
import {type BiomeExclusionArea, type BiomeRule, readBiomeRule} from '../../../../core/editor/biome.models';
import type {Vec3} from '../../../../core/editor/editor.models';

export interface BiomeRuleFields {
    readonly ruleId: string;
    readonly seed: string;
    readonly density: string;
    readonly spacing: string;
    readonly scaleMin: string;
    readonly scaleMax: string;
    readonly yawMin: string;
    readonly yawMax: string;
    readonly layers: string;
    readonly elevationMin: string;
    readonly elevationMax: string;
    readonly slopeMin: string;
    readonly slopeMax: string;
    readonly filterMoisture: boolean;
    readonly moistureMin: string;
    readonly moistureMax: string;
}

export interface BiomePaletteDraft {
    readonly id: number;
    readonly choice: string;
    readonly weight: string;
}

export interface BiomeMeshOption {
    readonly choice: string;
    readonly model: string;
    readonly mesh: string;
    readonly label: string;
}

export function biomeMeshKey(model: string, mesh: string): string { return `${model}/${mesh}`; }

export function biomeRuleFields(saved?: BiomeRule): BiomeRuleFields {
    return {
        ruleId: saved?.rule_id ?? crypto.randomUUID(),
        seed: String(saved?.seed ?? 1), density: String(saved?.density_per_square_metre ?? 0.1),
        spacing: String(saved?.minimum_spacing_metres ?? 1),
        scaleMin: String(saved?.scale_range[0] ?? 0.8), scaleMax: String(saved?.scale_range[1] ?? 1.2),
        yawMin: String(saved?.yaw_range_degrees[0] ?? 0), yawMax: String(saved?.yaw_range_degrees[1] ?? 360),
        layers: String(saved?.surface_layers ?? 0xffff_ffff),
        elevationMin: String(saved?.elevation[0] ?? -1_000_000), elevationMax: String(saved?.elevation[1] ?? 1_000_000),
        slopeMin: String(saved?.slope_degrees[0] ?? 0), slopeMax: String(saved?.slope_degrees[1] ?? 45),
        filterMoisture: !!saved?.moisture, moistureMin: String(saved?.moisture?.[0] ?? 0), moistureMax: String(saved?.moisture?.[1] ?? 1),
    };
}

function unsigned(raw: string): number | null {
    const text = raw.trim();
    return /^[0-9]{1,10}$/.test(text) && Number(text) <= 0xffff_ffff ? Number(text) : null;
}

export function buildBiomeRule(fields: BiomeRuleFields, rows: readonly BiomePaletteDraft[], meshes: readonly BiomeMeshOption[]): BiomeRule | null {
    const palette = rows.map(row => {
        const item = meshes.find(mesh => mesh.choice === row.choice);
        return {model: item?.model, mesh: item?.mesh, weight: parseF32(row.weight)};
    });
    try {
        return readBiomeRule({
            schema_version: 1, rule_id: fields.ruleId, seed: unsigned(fields.seed), palette,
            density_per_square_metre: parseF32(fields.density), minimum_spacing_metres: parseF32(fields.spacing),
            scale_range: [parseF32(fields.scaleMin), parseF32(fields.scaleMax)],
            yaw_range_degrees: [parseF32(fields.yawMin), parseF32(fields.yawMax)],
            surface_layers: unsigned(fields.layers), elevation: [parseF32(fields.elevationMin), parseF32(fields.elevationMax)],
            slope_degrees: [parseF32(fields.slopeMin), parseF32(fields.slopeMax)],
            moisture: fields.filterMoisture ? [parseF32(fields.moistureMin), parseF32(fields.moistureMax)] : null,
        });
    } catch { return null; }
}

export interface BiomeBoundsFields {
    readonly minX: string; readonly minY: string; readonly minZ: string;
    readonly maxX: string; readonly maxY: string; readonly maxZ: string;
}

export interface BiomeExclusionFields {
    readonly id: number;
    readonly minX: string;
    readonly minZ: string;
    readonly maxX: string;
    readonly maxZ: string;
}

export function biomeExclusionAreas(rows: readonly BiomeExclusionFields[]): readonly BiomeExclusionArea[] | null {
    const areas: BiomeExclusionArea[] = [];
    for (const row of rows) {
        const minX = parseF32(row.minX), minZ = parseF32(row.minZ), maxX = parseF32(row.maxX), maxZ = parseF32(row.maxZ);
        if (minX === null || minZ === null || maxX === null || maxZ === null || Math.fround(minX) >= Math.fround(maxX) ||
            Math.fround(minZ) >= Math.fround(maxZ) || [minX, minZ, maxX, maxZ].some(value => Math.abs(value) > 10_000_000)) {
            return null;
        }
        areas.push({min_xz: [minX, minZ], max_xz: [maxX, maxZ]});
    }
    return areas;
}

export function biomeBounds(fields: BiomeBoundsFields): {readonly min: Vec3; readonly max: Vec3} | null {
    const minX = parseF32(fields.minX), minY = parseF32(fields.minY), minZ = parseF32(fields.minZ);
    const maxX = parseF32(fields.maxX), maxY = parseF32(fields.maxY), maxZ = parseF32(fields.maxZ);
    if (minX === null || minY === null || minZ === null || maxX === null || maxY === null || maxZ === null ||
        Math.fround(minX) >= Math.fround(maxX) || Math.fround(minY) >= Math.fround(maxY) || Math.fround(minZ) >= Math.fround(maxZ) ||
        [minX, minY, minZ, maxX, maxY, maxZ].some(value => Math.abs(value) > 10_000_000)) return null;
    return {min: [minX, minY, minZ], max: [maxX, maxY, maxZ]};
}
