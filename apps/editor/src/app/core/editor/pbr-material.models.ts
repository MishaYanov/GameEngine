import type {Vec3} from './editor.models';

export interface PbrMaterialOverride {
    readonly metallic?: number | null;
    readonly roughness?: number | null;
    readonly weathering?: PbrWeatheringLayer | null;
}

export interface PbrWeatheringLayer {
    readonly mask_asset_id: string;
    readonly base_color_linear: Vec3;
    readonly metallic: number;
    readonly roughness: number;
    readonly strength: number;
}
