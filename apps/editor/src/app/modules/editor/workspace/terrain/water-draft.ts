import {parseF32} from '../../../../core/editor/authoring-number';
import {validCatalogAssetId} from '../../../../core/editor/editor-components';
import type {Vec3} from '../../../../core/editor/editor.models';
import {MAX_WATER_POINTS, type RiverPoint, type WaterRecipe, type WaterSurfaceDraft, WATER_POSITION_LIMIT} from '../../../../core/editor/water.models';

export interface WaterPointDraft {
    readonly id: number;
    readonly x: string;
    readonly y: string;
    readonly z: string;
    readonly width: string;
    readonly speed: string;
}

export interface WaterDraftFields {
    readonly name: string;
    readonly kind: WaterRecipe['shape']['kind'];
    readonly x: string;
    readonly y: string;
    readonly z: string;
    readonly elevation: string;
    readonly red: string;
    readonly green: string;
    readonly blue: string;
    readonly opacity: string;
    readonly pattern: string;
}

export function waterNumber(raw: string, min: number, max: number): number | null {
    const parsed = parseF32(raw);
    return parsed !== null && parsed >= min && parsed <= max ? parsed : null;
}

export function waterPoint(id: number, position: Vec3 = [0, 0, 0], width = 2, speed = 1): WaterPointDraft {
    return {id, x: String(position[0]), y: String(position[1]), z: String(position[2]), width: String(width), speed: String(speed)};
}

export function waterDraft(recipe?: WaterRecipe, name = 'River', origin: Vec3 = [0, 0, 0]): WaterDraftFields {
    const color = recipe?.color_linear ?? [0.04, 0.22, 0.33];
    return {name, kind: recipe?.shape.kind ?? 'river', x: String(origin[0]), y: String(origin[1]), z: String(origin[2]),
        elevation: String(recipe?.shape.kind === 'body' ? recipe.shape.elevation : 0),
        red: String(color[0]), green: String(color[1]), blue: String(color[2]), opacity: String(recipe?.opacity ?? 0.65),
        pattern: recipe?.surface_pattern ?? ''};
}

function coordinate(raw: string): number | null {
    return waterNumber(raw, -WATER_POSITION_LIMIT, WATER_POSITION_LIMIT);
}

function buildShape(kind: WaterRecipe['shape']['kind'], points: readonly WaterPointDraft[], elevation: string): WaterRecipe['shape'] | null {
    if (points.length < (kind === 'river' ? 2 : 3) || points.length > MAX_WATER_POINTS) return null;
    if (kind === 'body') {
        const height = coordinate(elevation);
        if (height === null) return null;
        const boundary: [number, number][] = [];
        for (const point of points) {
            const x = coordinate(point.x), z = coordinate(point.z);
            if (x === null || z === null) return null;
            boundary.push([x, z]);
        }
        return {kind, boundary, elevation: height};
    }
    const river: RiverPoint[] = [];
    for (const point of points) {
        const x = coordinate(point.x), y = coordinate(point.y), z = coordinate(point.z);
        const width = waterNumber(point.width, 0.05, 1024), speed = waterNumber(point.speed, 0, 30);
        if (x === null || y === null || z === null || width === null || speed === null) return null;
        river.push({position: [x, y, z], width, speed});
    }
    return {kind, points: river};
}

export function buildWaterDraft(fields: WaterDraftFields, points: readonly WaterPointDraft[], key: string): WaterSurfaceDraft | null {
    const name = fields.name.trim(), shape = buildShape(fields.kind, points, fields.elevation);
    const x = coordinate(fields.x), y = coordinate(fields.y), z = coordinate(fields.z);
    const red = waterNumber(fields.red, 0, 1), green = waterNumber(fields.green, 0, 1), blue = waterNumber(fields.blue, 0, 1);
    const opacity = waterNumber(fields.opacity, 0, 1);
    if (!name || name.length > 128 || !shape || x === null || y === null || z === null ||
        red === null || green === null || blue === null || opacity === null ||
        (fields.pattern && !validCatalogAssetId(fields.pattern))) return null;
    return {
        ...(key ? {key} : {}), name, position: [x, y, z], recipe: {
            schema_version: 1, shape, color_linear: [red, green, blue], opacity, surface_pattern: fields.pattern || null,
        },
    };
}
