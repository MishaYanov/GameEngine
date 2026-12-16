import {parseF32} from '../../../../core/editor/authoring-number';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import {validGameActionId} from '../../../../core/game-input/game-input.models';
import {
    type MaterialBinding, type MaterialDefinition, type MaterialParameters, type MaterialValue,
    MAX_MATERIAL_PARAMETERS, validMaterialValue,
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
    if (name === 'saturation') throw new Error('saturation must be a float from 0 to 1.');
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
