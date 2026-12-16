import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {MaterialBinding, MaterialRecord} from '../../../../core/editor/material-assets.models';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {ComponentEditor, type ComponentEditIntent} from '../components/component-editor';
import {STANDARD_SURFACE} from './material-draft';

const id = '11111111-1111-4111-8111-111111111111';
const copyId = '22222222-2222-4222-8222-222222222222';
const textureId = '33333333-3333-4333-8333-333333333333';
const stone: MaterialRecord = {id, path: 'materials/stone.material.json', fingerprint: 'a'.repeat(64), definition: STANDARD_SURFACE};
const copy: MaterialRecord = {...stone, id: copyId, path: 'materials/stone-copy.material.json'};
const scope = {workspaceGeneration: 3, nativeGeneration: 4, revision: 9};

describe('Mesh Renderer material assets', () => {
    const prototype = HTMLDialogElement.prototype;
    const show = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const close = Object.getOwnPropertyDescriptor(prototype, 'close');

    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {
            configurable: true, value(this: HTMLDialogElement) { this.setAttribute('open', ''); },
        });
        Object.defineProperty(prototype, 'close', {
            configurable: true, value(this: HTMLDialogElement) { this.removeAttribute('open'); },
        });
    });

    afterAll(() => {
        if (show) Object.defineProperty(prototype, 'showModal', show);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (close) Object.defineProperty(prototype, 'close', close);
        else Reflect.deleteProperty(prototype, 'close');
    });

    async function setup(binding?: MaterialBinding) {
        const generation = signal(3);
        const save = vi.fn<() => Promise<MaterialRecord>>();
        const load = vi.fn(async () => stone);
        const list = vi.fn(async () => [stone]);
        TestBed.configureTestingModule({providers: [
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => ({}), save: vi.fn()}},
            {provide: EditorService, useValue: {
                capabilities: () => ({material_assets: true}), workspaceGeneration: generation, authoringScope: async () => scope,
                catalogueFiles: () => [{kind: 'texture', asset_id: textureId, name: 'Noise', path: 'textures/noise.png'}],
                assets: async () => [], listMaterials: list, openMaterial: load, saveMaterial: save,
            }},
        ]});
        const fixture = TestBed.createComponent(ComponentEditor);
        const root = fixture.nativeElement as HTMLElement;
        const intents: ComponentEditIntent[] = [];
        fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
        fixture.componentRef.setInput('components', [{
            id: 'mesh', schema_version: 1, enabled: true, data: {
                kind: 'mesh_renderer', model_path: 'statue.glb',
                material: binding ? {base_color_factor: [1, 1, 1, 1], binding} : null,
            },
        }]);
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('ownerKey', 'stone');
        fixture.componentRef.setInput('contextKey', 'level:stone');
        await fixture.whenStable();
        root.querySelector<HTMLButtonElement>('[aria-label="Edit Mesh Renderer"]')!.click();
        await fixture.whenStable();
        const button = (name: string) => [...root.querySelectorAll('button')].find(el => el.textContent.trim() === name)!;
        const click = async (name: string) => {
            expect(button(name)?.disabled, name).toBe(false);
            button(name).click();
            await fixture.whenStable();
        };
        const set = async (selector: string, text: string) => {
            const field = root.querySelector<HTMLInputElement | HTMLSelectElement>(selector)!;
            field.value = text;
            field.dispatchEvent(new Event(field instanceof HTMLSelectElement ? 'change' : 'input', {bubbles: true}));
            await fixture.whenStable();
        };
        const pick = async (selector: string) => {
            const picker = root.querySelector<HTMLInputElement>(selector)!;
            picker.click();
            await fixture.whenStable();
            picker.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
            await fixture.whenStable();
        };
        await vi.waitFor(() => expect(button('New material').matches(':disabled')).toBe(false));
        return {root, intents, save, load, click, button, set, pick, generation, fixture};
    }

    it('creates a definition with a catalog texture and assigns only the new identity on Apply', async () => {
        const {click, set, pick, button, root, intents, save} = await setup();
        await click('New material');
        await set('dialog input[name="materialPath"]', 'materials/stone.material.json');
        await click('Add parameter');
        await set('dialog fieldset:last-of-type input[name="parameter"]', 'detail');
        await set('dialog fieldset:last-of-type select', 'texture');
        expect(button('Save material').disabled).toBe(true);
        await pick('dialog input[role="combobox"]');
        const definition = {...STANDARD_SURFACE, parameters: {...STANDARD_SURFACE.parameters,
            detail: {type: 'texture' as const, value: textureId}}};
        save.mockResolvedValueOnce({...stone, definition});
        const report = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(item => item.id)).toEqual([]);
        await click('Save material');
        expect(save).toHaveBeenCalledExactlyOnceWith(stone.path, definition, null, scope);
        expect(intents).toEqual([]);
        await click('Apply Component');
        expect(intents).toMatchObject([{kind: 'replace', component: {data: {material: {binding: {asset_id: id}}}}}]);
    });

    it('adds surface controls at neutral defaults and validates their local overrides independently', async () => {
        const {click, set, button, intents, save} = await setup({asset_id: id});
        await click('Edit shared material');
        for (const name of ['texture contribution', 'normal strength', 'emission intensity', 'dissolve', 'transparency', 'displacement']) {
            await click('Add ' + name);
            expect(button('Add ' + name).disabled).toBe(true);
        }
        await set('dialog input[aria-label="normal_strength Value"]', '2.1');
        expect(button('Save material').disabled).toBe(true);
        await set('dialog input[aria-label="normal_strength Value"]', '1');
        const definition = {...STANDARD_SURFACE, parameters: {...STANDARD_SURFACE.parameters,
            texture_contribution: {type: 'float', value: 1}, normal_strength: {type: 'float', value: 1},
            emission_intensity: {type: 'float', value: 1}, dissolve: {type: 'float', value: 0}, transparency: {type: 'float', value: 0},
            displacement: {type: 'float', value: 0},
        }} as const;
        save.mockResolvedValueOnce({...stone, definition});
        await click('Save material');
        expect(save).toHaveBeenCalledExactlyOnceWith(null, definition, stone, scope);
        await click('Override emission intensity');
        await set('input[aria-label="emission_intensity Value"]', '17');
        expect(button('Apply Component').disabled).toBe(true);
        await set('input[aria-label="emission_intensity Value"]', '16');
        await click('Override displacement');
        await set('input[aria-label="displacement Value"]', '2.1');
        expect(button('Apply Component').disabled).toBe(true);
        await set('input[aria-label="displacement Value"]', '1.5');
        await click('Apply Component');
        expect(intents).toMatchObject([{component: {data: {material: {binding: {asset_id: id, overrides: {
            emission_intensity: {type: 'float', value: 16}, displacement: {type: 'float', value: 1.5},
        }}}}}}]);
        expect(save).toHaveBeenCalledTimes(1);
    });

    it('creates neutral reflection defaults and assigns the probe and planar intensity locally', async () => {
        const {click, set, button, root, intents, save} = await setup({asset_id: id});
        await click('Edit shared material');
        await click('Add reflection');
        await click('Add reflection probe');
        await click('Add planar reflection');
        expect(button('Add reflection probe').disabled).toBe(true);
        expect(root.textContent).toContain('Only one mesh per scene');
        await set('dialog input[aria-label="reflection_probe X half-extent"]', '0');
        expect(button('Save material').disabled).toBe(true);
        await set('dialog input[aria-label="reflection_probe X half-extent"]', '4');
        const definition = {...STANDARD_SURFACE, parameters: {...STANDARD_SURFACE.parameters,
            reflection: {type: 'float', value: 0}, reflection_probe: {type: 'vector4', value: [4, 5, 5, 0]},
            planar_reflection: {type: 'float', value: 0},
        }} as const;
        save.mockResolvedValueOnce({...stone, definition});
        await click('Save material');
        expect(save).toHaveBeenCalledExactlyOnceWith(null, definition, stone, scope);
        await click('Override reflection probe');
        await set('input[aria-label="reflection_probe Intensity"]', '0.5');
        await click('Override planar reflection');
        await set('input[aria-label="planar_reflection Intensity"]', '2');
        expect(button('Apply Component').disabled).toBe(true);
        await set('input[aria-label="planar_reflection Intensity"]', '0.75');
        await click('Apply Component');
        expect(intents).toMatchObject([{component: {data: {material: {binding: {asset_id: id, overrides: {
            reflection_probe: {type: 'vector4', value: [4, 5, 5, 0.5]}, planar_reflection: {type: 'float', value: 0.75},
        }}}}}}]);
    });

    it('adds named masks, validates their geometry and applies independent mesh overrides', async () => {
        const {click, set, button, root, intents, save} = await setup({asset_id: id});
        await click('Edit shared material');
        await click('Add mesh mask');
        await click('Add sphere mask');
        expect(button('Add mesh mask').disabled).toBe(true);
        expect(button('Add sphere mask').disabled).toBe(true);
        expect(root.textContent).toContain('The strongest mask wins');
        await set('dialog input[aria-label="saturation_mask Strength"]', '0.75');
        await set('dialog input[aria-label="saturation_sphere Radius"]', '0.25');
        expect(button('Save material').disabled).toBe(true);
        expect(root.querySelector('dialog [role="status"]')?.textContent).toContain('Inward feather');
        await set('dialog input[aria-label="saturation_sphere Inward feather"]', '0.1');
        const definition = {...STANDARD_SURFACE, parameters: {...STANDARD_SURFACE.parameters,
            saturation_mask: {type: 'float', value: 0.75}, saturation_sphere: {type: 'vector3', value: [0.25, 0.1, 1]},
        }} as const;
        save.mockResolvedValueOnce({...stone, definition});
        await click('Save material');
        expect(save).toHaveBeenCalledExactlyOnceWith(null, definition, stone, scope);
        await click('Override mesh mask');
        await click('Override sphere mask');
        await set('input[aria-label="saturation_mask Strength"]', '0');
        await set('input[aria-label="saturation_sphere Weight"]', '2');
        expect(button('Apply Component').disabled).toBe(true);
        await click('Reset sphere mask');
        await click('Override sphere mask');
        await set('input[aria-label="saturation_sphere Weight"]', '0.25');
        await click('Apply Component');
        expect(intents).toMatchObject([{component: {data: {material: {binding: {asset_id: id, overrides: {
            saturation_mask: {type: 'float', value: 0},
            saturation_sphere: {type: 'vector3', value: [0.25, 0.1, 0.25]},
        }}}}}}]);
        expect(definition.parameters.saturation_sphere.value).toEqual([0.25, 0.1, 1]);
        expect(save).toHaveBeenCalledTimes(1);
    });

    it('chooses a known material and applies a sparse zero override without writing the definition', async () => {
        const {click, pick, set, load, intents, save, button} = await setup();
        await pick('editor-material-binding-fields input[role="combobox"]');
        await vi.waitFor(() => expect(button('Override saturation')).toBeTruthy());
        expect(load).toHaveBeenCalledWith(id, scope);
        await click('Override saturation');
        await set('input[aria-label="saturation Value"]', '2');
        expect(button('Apply Component').disabled).toBe(true);
        await set('input[aria-label="saturation Value"]', '0');
        await click('Apply Component');
        expect(intents).toMatchObject([{component: {data: {material: {binding: {asset_id: id, overrides: {
            saturation: {type: 'float', value: 0},
        }}}}}}]);
        expect(save).not.toHaveBeenCalled();
        expect(stone.definition.parameters['saturation'].value).toBe(1);
    });

    it('resets individual overrides and repairs stale declarations without clearing the binding', async () => {
        const {click, button, intents} = await setup({asset_id: id, overrides: {
            saturation: {type: 'float', value: 0}, removed: {type: 'integer', value: 7},
        }});
        expect(button('Apply Component').disabled).toBe(true);
        await click('Reset saturation');
        expect(button('Override saturation')).toBeTruthy();
        await click('Reset all overrides');
        await click('Apply Component');
        const intent = intents[0];
        if (intent.kind !== 'replace' || intent.component.data.kind !== 'mesh_renderer') throw new Error('Expected mesh edit');
        expect(intent.component.data.material?.binding).toEqual({asset_id: id});
    });

    it('holds a rejected shared edit for review and can publish the draft under a new identity', async () => {
        const {root, click, save, set, intents} = await setup({asset_id: id});
        await click('Edit shared material');
        await set('dialog input[aria-label="saturation Value"]', '0.5');
        const definition = {...STANDARD_SURFACE, parameters: {...STANDARD_SURFACE.parameters,
            saturation: {type: 'float' as const, value: 0.5}}};
        save.mockRejectedValueOnce(new Error('Shared material changed on disk')).mockResolvedValueOnce({...copy, definition});
        await click('Save material');
        expect(save).toHaveBeenNthCalledWith(1, null, definition, stone, scope);
        expect(root.querySelector('dialog [role="alert"]')?.textContent).toContain('changed on disk');
        expect(root.querySelector<HTMLInputElement>('dialog input[aria-label="saturation Value"]')?.value).toBe('0.5');
        expect(intents).toEqual([]);
        await click('Save as copy…');
        await click('Save material');
        expect(save).toHaveBeenNthCalledWith(2, copy.path, definition, null, scope);
        await click('Apply Component');
        expect(intents).toMatchObject([{component: {data: {material: {binding: {asset_id: copyId}}}}}]);
    });

    it('duplicates the definition without the mesh overrides and ignores a late save from the previous project', async () => {
        const {fixture, save, generation, click, root, intents} = await setup({
            asset_id: id, overrides: {saturation: {type: 'float', value: 0}},
        });
        await click('Duplicate material');
        let finish!: (asset: MaterialRecord) => void;
        save.mockReturnValueOnce(new Promise(resolve => finish = resolve));
        await click('Save material');
        expect(save).toHaveBeenCalledExactlyOnceWith(copy.path, stone.definition, null, scope);
        generation.set(4);
        await fixture.whenStable();
        finish(copy);
        await fixture.whenStable();
        expect(root.textContent).not.toContain('Material saved.');
        expect(intents).toEqual([]);
    });
});
