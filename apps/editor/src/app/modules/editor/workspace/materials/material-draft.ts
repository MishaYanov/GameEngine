import {parseF32} from '../../../../core/editor/authoring-number';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import {validGameActionId} from '../../../../core/game-input/game-input.models';
import {MATERIAL_FLOATS, materialFloat} from '../../../../core/editor/material-float.models';
import {
    type MaterialBinding, type MaterialDefinition, type MaterialParameters, type MaterialValue,
    MAX_MATERIAL_PARAMETERS, MAX_PROBE_HALF_EXTENT, MAX_SATURATION_RADIUS, validMaterialValue,
} from '../../../../core/editor/material-assets.models';

export interface ParameterDraft {
    readonly name: string;
    readonly type: MaterialValue['type'];
    readonly values: readonly string[];
}

export interface BindingDraft {
    readonly assetId: string;
    readonly overrides: readonly ParameterDraft[];
}

export const FLOAT_PRESETS = MATERIAL_FLOATS.map(channel => ({
    name: channel.name, type: 'float' as const, label: channel.label.toLowerCase(), values: [String(channel.neutral)],
}));

interface SurfacePreset extends ParameterDraft {
    readonly label: string;
    readonly fields: readonly string[];
    readonly hint: string;
}

export const MASK_PRESETS: readonly SurfacePreset[] = [
    {
        name: 'saturation_mask', type: 'float', label: 'mesh mask', values: ['1'], fields: ['Strength'],
        hint: 'Protect the whole mesh from scene saturation. Use 0 for no protection or 1 for full protection.',
    },
    {
        name: 'saturation_sphere', type: 'vector3', label: 'sphere mask', values: ['2', '0.5', '1'],
        fields: ['Radius', 'Inward feather', 'Weight'],
        hint: 'Center the sphere on the object origin. Radius and inward feather use world units. Weight controls protection from 0 to 1.',
    },
];

export const MASK_HINT = 'The strongest mask wins where masks overlap. In Scene Information, use Manual or Adaptive exposure and set Post-processing saturation above or below 1.';

export const REFLECTION_PRESETS: readonly SurfacePreset[] = [
    {
        name: 'reflection_probe', type: 'vector4', label: 'reflection probe', values: ['5', '5', '5', '0'],
        fields: ['X half-extent', 'Y half-extent', 'Z half-extent', 'Intensity'],
        hint: 'Enter the distance from the object origin to each face of the probe in world units. Intensity ranges from 0 to 1.',
    },
    {
        name: 'planar_reflection', type: 'float', label: 'planar reflection', values: ['0'], fields: ['Intensity'],
        hint: 'Use a horizontal plane at the object’s world Y position. Intensity ranges from 0 to 1.',
    },
];

export const REFLECTION_HINT = 'Only one mesh per scene can have a nonzero probe intensity and one can have a nonzero planar intensity. For shared materials, leave the defaults at 0 and override the chosen mesh.';

const surfacePresets = [...MASK_PRESETS, ...REFLECTION_PRESETS];

export function surfacePreset(row: ParameterDraft): SurfacePreset | undefined {
    return surfacePresets.find(preset => preset.name === row.name && preset.type === row.type);
}

export const MATERIAL_TYPES: Readonly<Record<MaterialValue['type'], string>> = {
    float: 'Float', integer: 'Integer', boolean: 'Boolean', color: 'Color (linear RGBA)',
    vector2: 'Vector 2', vector3: 'Vector 3', vector4: 'Vector 4', texture: 'Texture',
};

export const STANDARD_SURFACE: MaterialDefinition = {
    schema_version: 1, parameters: {
        base_color: {type: 'color', value: [1, 1, 1, 1]},
        saturation: {type: 'float', value: 1},
    },
};

export function newParameter(name: string, type: MaterialValue['type']): ParameterDraft {
    const values = {
        float: ['0'], integer: ['0'], boolean: ['false'], color: ['1', '1', '1', '1'],
        vector2: ['0', '0'], vector3: ['0', '0', '0'], vector4: ['0', '0', '0', '0'], texture: [''],
    };
    return {name, type, values: values[type]};
}

export function parameterDrafts(parameters: MaterialParameters): readonly ParameterDraft[] {
    return Object.entries(parameters).map(([name, {type, value}]) => ({
        name, type, values: Array.isArray(value) ? value.map(String) : [String(value)],
    }));
}

export function bindingDraft(binding?: MaterialBinding): BindingDraft {
    return {assetId: binding?.asset_id ?? '', overrides: parameterDrafts(binding?.overrides ?? {})};
}

function typedValue({name, type, values}: ParameterDraft): MaterialValue {
    const scalar = values[0];
    const value = type === 'texture' ? scalar :
        type === 'boolean' ? scalar === 'true' : type === 'float' || type === 'integer' ? parseF32(scalar)
        : values.map(parseF32);
    const result = {type, value};
    if (validMaterialValue(name, result)) return result;
    if (name === 'base_color') throw new Error('base_color must be a color with four channels from 0 to 1.');
    const channel = materialFloat(name);
    if (channel) throw new Error(`${name} must be a float from 0 to ${channel.max}.`);
    if (name === 'saturation_mask') throw new Error('Mesh mask strength must be a float from 0 to 1.');
    if (name === 'planar_reflection') throw new Error('Planar reflection intensity must be a float from 0 to 1.');
    if (name === 'reflection_probe') {
        if (type !== 'vector4' || values.length !== 4) throw new Error('The reflection probe requires Vector 4.');
        if (values.slice(0, 3).map(parseF32).some(size => size === null || size <= 0 || size > MAX_PROBE_HALF_EXTENT))
            throw new Error(`Each probe half-extent must be greater than 0 and at most ${MAX_PROBE_HALF_EXTENT} world units.`);
        throw new Error('Reflection probe intensity must be between 0 and 1.');
    }
    if (name === 'saturation_sphere') {
        if (type !== 'vector3') throw new Error('The sphere mask requires Vector 3.');
        const radius = parseF32(values[0]);
        if (radius === null || radius <= 0 || radius > MAX_SATURATION_RADIUS)
            throw new Error(`Sphere radius must be greater than 0 and at most ${MAX_SATURATION_RADIUS} world units.`);
        const feather = parseF32(values[1]);
        if (feather === null || feather < 0 || feather > radius)
            throw new Error('Inward feather must be between 0 and the sphere radius.');
        throw new Error('Sphere weight must be between 0 and 1.');
    }
    if (type === 'color') throw new Error(`Enter four color channels from 0 to 1 for ${name}.`);
    if (type === 'integer') throw new Error(`Enter an integer from −2147483648 to 2147483647 for ${name}.`);
    if (type === 'texture') throw new Error(`Choose a project texture for ${name}.`);
    throw new Error(`Enter finite numeric values for ${name}.`);
}

export function parametersFromDraft(rows: readonly ParameterDraft[]): MaterialParameters {
    if (rows.length > MAX_MATERIAL_PARAMETERS) throw new Error(`Use at most ${MAX_MATERIAL_PARAMETERS} parameters.`);
    const result: Record<string, MaterialValue> = {};
    for (const row of rows) {
        if (!validGameActionId(row.name))
            throw new Error('Start each parameter ID with a lowercase letter. Use up to 32 lowercase letters, digits or underscores.');
        if (Object.hasOwn(result, row.name)) throw new Error(`The parameter ID ${row.name} is already in use.`);
        result[row.name] = typedValue(row);
    }
    return result;
}

export function bindingFromDraft(draft: BindingDraft): MaterialBinding | undefined {
    if (!draft.assetId) return undefined;
    if (!validCatalogAssetId(draft.assetId)) throw new Error('Choose a project material.');
    const overrides = parametersFromDraft(draft.overrides);
    return draft.overrides.length ? {asset_id: draft.assetId, overrides} : {asset_id: draft.assetId};
}

export function matchingParameter(parameters: MaterialParameters, row: ParameterDraft): boolean {
    return Object.hasOwn(parameters, row.name) && parameters[row.name].type === row.type;
}
