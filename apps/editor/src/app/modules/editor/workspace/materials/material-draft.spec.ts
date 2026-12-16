import {
    type MaterialDefinition, readMaterialCatalog, readMaterialRecord, validMaterialBinding, validMaterialPath,
} from '../../../../core/editor/material-assets.models';
import {
    bindingDraft, bindingFromDraft, matchingParameter, parameterDrafts, parametersFromDraft, STANDARD_SURFACE,
} from './material-draft';
import {formatEffect, INVERT_BASE, parseEffectSource, UV_BLEND} from './material-effect-draft';

const id = '11111111-1111-4111-8111-111111111111';
const asset = {id, path: 'materials/stone.material.json', fingerprint: 'a'.repeat(64)};
const definition: MaterialDefinition = {schema_version: 1, parameters: {
    ...STANDARD_SURFACE.parameters, enabled: {type: 'boolean', value: false},
    tiling: {type: 'vector2', value: [0.125, 2]}, direction: {type: 'vector3', value: [0.1, 0.2, -1]},
    weights: {type: 'vector4', value: [1, -4, -5, -8]}, count: {type: 'integer', value: -2147483648},
    detail: {type: 'texture', value: '22222222-2222-4222-8222-222222222222'},
}};

describe('shared material drafts', () => {
    it('retains loaded effects and rejects malformed shapes before native compilation', () => {
        for (const effect of [INVERT_BASE, UV_BLEND, {version: 1, emission: 0, expressions: [
            {op: 'parameter', name: 'base_color'},
        ]} as const]) {
            const entry = {...asset, definition: {...definition, effect}};
            expect(readMaterialRecord(entry)).toEqual(entry);
            expect(parseEffectSource(formatEffect(effect)!)).toEqual(effect);
        }
        expect(() => parseEffectSource(' ')).toThrow('Invalid effect JSON');
        expect(() => parseEffectSource(' '.repeat(65537))).toThrow('64 KiB');
        for (const effect of [
            {...UV_BLEND, expressions: [{op: 'unsupported'}]}, {...UV_BLEND, version: 2},
            {...UV_BLEND, expressions: [{op: 'color', value: [0, 1]}]},
            {...UV_BLEND, expressions: Array(17).fill({op: 'base'})},
            {...UV_BLEND, expressions: [{op: 'base', extra: true}]}, {...UV_BLEND, base_color: -1},
        ]) {
            expect(() => readMaterialRecord({...asset, definition: {...definition, effect}})).toThrow();
        }
    });

    it('preserves all declared types, including signed values, false and catalog-bound textures', () => {
        expect(readMaterialCatalog([asset])).toEqual([asset]);
        expect(readMaterialRecord({...asset, definition})).toEqual({...asset, definition});
        const rows = parameterDrafts(definition.parameters);
        expect(parametersFromDraft(rows)).toEqual(definition.parameters);
        expect(bindingFromDraft({assetId: id, overrides: rows})).toEqual({asset_id: id, overrides: definition.parameters});
        expect(validMaterialBinding({asset_id: id, overrides: definition.parameters})).toBe(true);
        expect(bindingFromDraft(bindingDraft({asset_id: id}))).toEqual({asset_id: id});
        expect(bindingFromDraft(bindingDraft())).toBeUndefined();
    });

    it('reserves the standard surface scalar names in definitions and overrides', () => {
        for (const [name, max] of Object.entries({saturation: 1, texture_contribution: 1, normal_strength: 2,
            emission_intensity: 16, dissolve: 1, transparency: 1, displacement: 2, reflection: 1})) {
            for (const value of [0, max]) {
                const parameters = {[name]: {type: 'float' as const, value}};
                expect(parametersFromDraft(parameterDrafts(parameters))).toEqual(parameters);
                expect(validMaterialBinding({asset_id: id, overrides: parameters})).toBe(true);
            }
            for (const wrong of [{type: 'float', value: -1}, {type: 'float', value: max + 0.1}, {type: 'integer', value: 1}]) {
                const parameters = {[name]: wrong};
                expect(validMaterialBinding({asset_id: id, overrides: parameters})).toBe(false);
                expect(() => readMaterialRecord({...asset, definition: {schema_version: 1, parameters}})).toThrow();
            }
        }
    });

    it('bounds the probe half-extents and both local reflection intensities', () => {
        const values = {
            reflection_probe: {type: 'vector4', value: [0.01, 1, 100000, 1]},
            planar_reflection: {type: 'float', value: 0},
        } as const;
        expect(parametersFromDraft(parameterDrafts(values))).toEqual(values);
        expect(validMaterialBinding({asset_id: id, overrides: values})).toBe(true);
        for (const overrides of [
            {reflection_probe: {type: 'vector3', value: [1, 1, 1]}},
            {reflection_probe: {type: 'vector4', value: [1, 1, 0, 1]}},
            {reflection_probe: {type: 'vector4', value: [100001, 2, 1, 1]}},
            {reflection_probe: {type: 'vector4', value: [1, 1, 1, 1.1]}},
            {planar_reflection: {type: 'integer', value: 1}}, {planar_reflection: {type: 'float', value: -1}},
        ]) {
            expect(validMaterialBinding({asset_id: id, overrides})).toBe(false);
            expect(() => readMaterialRecord({...asset, definition: {schema_version: 1, parameters: overrides}})).toThrow();
        }
    });

    it('round-trips mesh and sphere masks at their limits in definitions and overrides', () => {
        const parameters = {
            saturation_mask: {type: 'float', value: 0},
            saturation_sphere: {type: 'vector3', value: [100000, 100000, 1]},
        } as const;
        const shared = readMaterialRecord({...asset, definition: {schema_version: 1, parameters}});
        const rows = parameterDrafts(shared.definition.parameters);
        expect(parametersFromDraft(rows)).toEqual(parameters);
        expect(bindingFromDraft({assetId: id, overrides: rows})).toEqual({asset_id: id, overrides: parameters});
        expect(validMaterialBinding({asset_id: id, overrides: {
            saturation_mask: {type: 'float', value: 1}, saturation_sphere: {type: 'vector3', value: [0.01, 0, 0]},
        }})).toBe(true);
    });

    it('rejects wrong mask types, invalid radii, feather beyond the radius and out-of-range weights', () => {
        for (const row of [
            {name: 'saturation_mask', type: 'integer', values: ['1']},
            {name: 'saturation_mask', type: 'float', values: ['1.01']},
            {name: 'saturation_sphere', type: 'vector2', values: ['2', '1']},
            {name: 'saturation_sphere', type: 'vector3', values: ['0', '0', '0']},
            {name: 'saturation_sphere', type: 'vector3', values: ['100001', '1', '1']},
            {name: 'saturation_sphere', type: 'vector3', values: ['1', '1.01', '1']},
            {name: 'saturation_sphere', type: 'vector3', values: ['1', '-1', '1']},
            {name: 'saturation_sphere', type: 'vector3', values: ['1', '0', '1.01']},
        ] as const) {
            const value = row.values.length === 1 ? Number(row.values[0]) : row.values.map(Number);
            const parameters = {[row.name]: {type: row.type, value}};
            expect(validMaterialBinding({asset_id: id, overrides: parameters})).toBe(false);
            expect(() => readMaterialRecord({...asset, definition: {schema_version: 1, parameters}})).toThrow();
            expect(() => bindingFromDraft({assetId: id, overrides: [row]})).toThrow();
        }
    });

    it('rejects invalid catalog identities, stale shapes, unsupported versions and non-project paths', () => {
        expect(() => readMaterialCatalog([asset, asset])).toThrow();
        expect(() => readMaterialCatalog([{...asset, fingerprint: 'bad'}])).toThrow();
        expect(() => readMaterialRecord({...asset, definition: {...definition, schema_version: 2}})).toThrow();
        for (const path of ['../a.material.json', '/a.material.json', 'C:/a.material.json', '.material.json', 'a.json'])
            expect(validMaterialPath(path)).toBe(false);
        expect(validMaterialBinding({asset_id: 'materials/file.material.json'})).toBe(false);
        expect(validMaterialBinding({asset_id: id, arbitrary: true})).toBe(false);
        const row = parameterDrafts({custom: {type: 'float', value: 0}})[0];
        expect(matchingParameter({}, row)).toBe(false);
        expect(matchingParameter({custom: {type: 'integer', value: 0}}, row)).toBe(false);
    });

    it('rejects invalid reserved types, malformed channels, overflow and unsupported parameters on the wire', () => {
        for (const parameters of [
            {saturation: {type: 'float', value: 1.1}}, {saturation: {type: 'integer', value: 1}},
            {base_color: {type: 'vector4', value: [1, 1, 1, 1]}}, {x: {type: 'color', value: [1, 1, 1, -0.1]}},
            {x: {type: 'vector2', value: [1, 2, 3]}}, {x: {type: 'vector3', value: [1, 1e39, 1]}},
            {x: {type: 'texture', value: 'missing.png'}}, {x: {type: 'boolean', value: 'true'}},
            {x: {type: 'integer', value: 2147483648}}, {x: {type: 'unknown', value: 3}},
        ]) {
            expect(validMaterialBinding({asset_id: id, overrides: parameters})).toBe(false);
            expect(() => readMaterialRecord({...asset, definition: {schema_version: 1, parameters}})).toThrow();
        }
    });

    it('keeps invalid numeric drafts editable without serializing them or overwriting duplicate keys', () => {
        const row = {name: 'gain', type: 'float' as const, values: ['0']};
        expect(() => parametersFromDraft([row, row])).toThrow('already in use');
        expect(() => parametersFromDraft([{...row, name: '9gain'}])).toThrow('lowercase');
        expect(() => parametersFromDraft([{...row, name: 'saturation', values: ['2']}])).toThrow('saturation');
        expect(() => parametersFromDraft([{...row, type: 'integer', values: ['1.5']}])).toThrow('integer');
        for (const text of ['NaN', '1e100', '', '4e-100']) {
            expect(() => parametersFromDraft([{...row, values: [text]}])).toThrow('finite');
        }
        const rows = Array.from({length: 64}, (_, index) => ({...row, name: 'gain_' + index}));
        expect(Object.keys(parametersFromDraft(rows))).toHaveLength(64);
        expect(() => parametersFromDraft([...rows, row])).toThrow('64');
    });
});
