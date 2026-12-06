import {parseF32} from '../../../../core/editor/authoring-number';
import {validCatalogAssetId} from '../../../../core/editor/editor-components';
import type {PbrMaterialOverride} from '../../../../core/editor/pbr-material.models';

export interface PbrMaterialDraft {
    enabled: boolean;
    metallic: string;
    roughness: string;
    weathering: {
        enabled: boolean;
        mask: string;
        strength: string;
        metallic: string;
        roughness: string;
        red: string;
        green: string;
        blue: string;
    };
}

export function pbrMaterialDraft(value?: PbrMaterialOverride | null): PbrMaterialDraft {
    const layer = value?.weathering;
    const [red, green, blue] = layer?.base_color_linear ?? [0.5, 0.5, 0.5];
    return {
        enabled: value != null,
        metallic: optionalText(value?.metallic),
        roughness: optionalText(value?.roughness),
        weathering: {
            enabled: layer != null,
            mask: layer?.mask_asset_id ?? '',
            strength: String(layer?.strength ?? 1),
            metallic: String(layer?.metallic ?? 0),
            roughness: String(layer?.roughness ?? 0.8),
            red: String(red), green: String(green), blue: String(blue),
        },
    };
}

export function pbrMaterialFromDraft(draft: PbrMaterialDraft): PbrMaterialOverride | undefined {
    if (!draft.enabled) return undefined;

    const metallic = optionalFactor(draft.metallic, 'Metallic');
    const roughness = optionalFactor(draft.roughness, 'Roughness');
    const settings = {
        ...(metallic === undefined ? {} : {metallic}),
        ...(roughness === undefined ? {} : {roughness}),
    };
    if (!draft.weathering.enabled) return settings;

    const layer = draft.weathering;
    if (!validCatalogAssetId(layer.mask)) throw new Error('Choose a project PNG Texture for the weathering mask.');
    return {
        ...settings,
        weathering: {
            mask_asset_id: layer.mask,
            base_color_linear: [factor(layer.red, 'Weathering red'), factor(layer.green, 'Weathering green'),
                factor(layer.blue, 'Weathering blue')],
            metallic: factor(layer.metallic, 'Weathering metallic'),
            roughness: factor(layer.roughness, 'Weathering roughness'),
            strength: factor(layer.strength, 'Mask strength'),
        },
    };
}

function optionalText(value: number | null | undefined): string {
    return value == null ? '' : String(value);
}

function optionalFactor(value: string, label: string): number | undefined {
    return value.trim() ? factor(value, label) : undefined;
}

function factor(raw: string, label: string): number {
    const value = parseF32(raw);
    if (value === null || value < 0 || value > 1) throw new Error(`${label} must be a number from 0 to 1.`);
    return value;
}
