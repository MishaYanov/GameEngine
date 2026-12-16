import {signal} from '@angular/core';
import {InspectorClipboard} from './inspector-clipboard';
import {TestBed} from '@angular/core/testing';
import {type ComponentEditIntent, ComponentEditor} from './component-editor';
import {
    type ComponentRecord,
    type ComponentTypeDescriptor,
    validComponentRecord,
} from '../../../../core/editor/editor-components';
import {DEFAULT_PARTICLE_EMITTER} from '../../../../core/editor/particle-emitter.models';
import type {MaterialOverride, ProjectAssetFile} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';

const interactable: ComponentTypeDescriptor = {
    type_id: 'engine.interactable', kind: 'interactable', label: 'Interactable',
    description: 'Game action and reach.', max_per_object: 1,
};
const nativeBehavior: ComponentTypeDescriptor = {
    type_id: 'engine.native_behavior', kind: 'native_behavior', label: 'Native Behavior',
    description: 'Built-in behavior.', max_per_object: 8,
};

it('shows an existing Terrain Tile without generic component controls', async () => {
    const fixture = TestBed.createComponent(ComponentEditor);
    const host: HTMLElement = fixture.nativeElement;
    const intents: ComponentEditIntent[] = [];
    const tile: ComponentRecord = {id: 'hill', schema_version: 1, enabled: true, data: {kind: 'terrain_tile', settings: {
        asset_id: '11111111-1111-4111-8111-111111111111', max_walkable_slope_degrees: 38,
    }}};
    fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
    fixture.componentRef.setInput('components', [tile]);
    fixture.componentRef.setInput('types', [interactable]);
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();

    const article = host.querySelector<HTMLElement>('article[aria-label="Terrain Tile"]');
    expect(article?.textContent).toContain('Maximum walkable slope 38°');
    expect(article?.textContent).toContain('Terrain settings are read-only');
    expect(article?.querySelector('button[role="switch"], .component-actions, details')).toBeNull();
    expect(host.querySelector('.component-add')).toBeNull();
    fixture.componentInstance.revealReference(tile.id, 'Terrain');
    await fixture.whenStable();
    expect(host.querySelector('.component-form')).toBeNull();
    expect(intents).toEqual([]);
});

it('filters closed property names, folds components and orders favorite types first', async () => {
    const fixture = TestBed.createComponent(ComponentEditor);
    const host: HTMLElement = fixture.nativeElement;
    const components: ComponentRecord[] = [
        {id: 'lamp', schema_version: 1, enabled: true, data: {kind: 'light', settings: {
            kind: 'point', color: [1, 1, 1], intensity: 1, range: 12,
        }}},
        {id: 'mesh', schema_version: 1, enabled: true, data: {kind: 'mesh_renderer', model_path: 'hall.glb'}},
    ];
    fixture.componentRef.setInput('components', components);
    fixture.componentRef.setInput('query', 'model path');
    await fixture.whenStable();
    expect(host.querySelectorAll('article')).toHaveLength(1);
    host.querySelector<HTMLButtonElement>('.favorite')!.click();
    host.querySelector<HTMLButtonElement>('.fold')!.click();
    fixture.componentRef.setInput('query', '');
    await fixture.whenStable();
    expect(host.querySelector('article')?.dataset['referenceComponent']).toBe('mesh');
    expect(host.querySelector<HTMLElement>('.component-body')?.hidden).toBe(true);
    fixture.componentInstance.expand('mesh');
    await fixture.whenStable();
    expect(host.querySelector<HTMLElement>('.component-body')?.hidden).toBe(false);
});

it('authors the range and ordered half-angles of a typed Spot Light', async () => {
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        capabilities: () => ({commands: [{name: 'set_scene_lighting'}]}),
    }}]});
    const fixture = TestBed.createComponent(ComponentEditor);
    const root: HTMLElement = fixture.nativeElement;
    const light: ComponentRecord = {id: 'lamp', schema_version: 1, enabled: true, data: {kind: 'light', settings: {
        kind: 'point', color: [1, 1, 1], intensity: 1, range: 12,
    }}};
    const intents: ComponentEditIntent[] = [];
    fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
    fixture.componentRef.setInput('components', [light]);
    fixture.componentRef.setInput('editable', true);
    fixture.componentRef.setInput('ownerKey', 'lamp');
    await fixture.whenStable();
    root.querySelector<HTMLButtonElement>('button[aria-label="Edit Light"]')!.click();
    await fixture.whenStable();
    const kind = root.querySelector<HTMLSelectElement>('fieldset.component-form select')!;
    kind.value = 'spot';
    kind.dispatchEvent(new Event('input', {bubbles: true}));
    kind.dispatchEvent(new Event('change', {bubbles: true}));
    await fixture.whenStable();
    const set = async (label: string, text: string) => {
        const field = [...root.querySelectorAll('label')].find(labelElement => labelElement.textContent.trim() === label)!
            .querySelector('input')!;
        field.value = text;
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    const apply = [...root.querySelectorAll('button')].find(button => button.textContent.trim() === 'Apply Component')!;
    await set('Outer half-angle (degrees)', '89.999999');
    expect(apply.disabled).toBe(true);
    await set('Outer half-angle (degrees)', '15');
    expect(apply.disabled).toBe(true);
    await set('Inner half-angle (degrees)', '0');
    await set('Range (metres)', '0');
    expect(apply.disabled).toBe(true);
    await set('Range (metres)', '12');
    apply.click();
    expect(intents).toEqual([{kind: 'replace', expected: JSON.stringify(light), component: {
        ...light, data: {kind: 'light', settings: {kind: 'spot', color: [1, 1, 1], intensity: 1, range: 12,
            spot: {inner_degrees: 0, outer_degrees: 15}}},
    }}]);
});

describe('PBR material Inspector', () => {
    const maskId = '11111111-1111-4111-8111-111111111111';
    const files: readonly ProjectAssetFile[] = [
        {name: 'Weather gradient', path: 'textures/weather.PNG', kind: 'texture', asset_id: maskId},
        {name: 'Other Texture', path: 'textures/color.jpg', kind: 'texture', asset_id: '22222222-2222-4222-8222-222222222222'},
        {name: 'Uncataloged PNG', path: 'textures/uncatalogued.png', kind: 'texture'},
    ];

    async function setup(material: MaterialOverride | null, capability: boolean) {
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
            capabilities: () => capability ? {pbr_materials: true} : {}, catalogueFiles: () => files, assets: async () => [],
        }}]});
        const fixture = TestBed.createComponent(ComponentEditor);
        const host: HTMLElement = fixture.nativeElement;
        const intents: ComponentEditIntent[] = [];
        fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
        fixture.componentRef.setInput('components', [{id: 'stone', schema_version: 1, enabled: true,
            data: {kind: 'mesh_renderer', model_path: 'models/stone.glb', material},
        } satisfies ComponentRecord]);
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('ownerKey', 'stone');
        fixture.componentRef.setInput('contextKey', 'main:stone');
        await fixture.whenStable();
        host.querySelector<HTMLButtonElement>('[aria-label="Edit Mesh Renderer"]')!.click();
        await fixture.whenStable();
        const field = (label: string) => [...host.querySelectorAll('label')]
            .find(element => element.textContent.trim() === label)?.querySelector('input') ?? null;
        const apply = [...host.querySelectorAll('button')].find(button => button.textContent.trim() === 'Apply Component')!;
        const toggle = async (label: string) => { field(label)!.click(); await fixture.whenStable(); };
        const set = async (input: HTMLInputElement, value: string) => {
            input.value = value;
            input.dispatchEvent(new Event('input', {bubbles: true}));
            await fixture.whenStable();
        };
        return {fixture, host, intents, field, apply, toggle, set};
    }

    it('keeps legacy tint editable when PBR capability is absent', async () => {
        const material: MaterialOverride = {base_color_factor: [0.25, 0.5, 0.75, 0.5]};
        const editor = await setup(material, false);
        expect(editor.field('PBR material')).toBeNull();
        expect(editor.field('Override material color')?.checked).toBe(true);
        editor.apply.click();
        expect(editor.intents).toMatchObject([{kind: 'replace', component: {data: {material}}}]);
    });

    it('validates saturation independently of tint and preserves the PBR override', async () => {
        const material: MaterialOverride = {base_color_factor: [1, 1, 1, 1], pbr: {roughness: 0.4}};
        const editor = await setup(material, true);
        const saturation = editor.field('Saturation')!;
        expect(saturation.value).toBe('');
        for (const invalid of ['NaN', '-0.1', '1.00001', '1e999']) {
            await editor.set(saturation, invalid);
            expect(editor.apply.disabled).toBe(true);
            expect(editor.host.querySelector('[role="status"].error')?.textContent).toContain('Saturation');
        }
        await editor.set(saturation, '0');
        expect(editor.field('Override material color')?.checked).toBe(false);
        editor.apply.click();
        expect(editor.intents).toMatchObject([{kind: 'replace', component: {data: {material: {...material, saturation: 0}}}}]);
    });

    it('clears a saturation-only override without leaving an implicit tint', async () => {
        const editor = await setup({base_color_factor: [1, 1, 1, 1], saturation: 0}, true);
        expect(editor.field('Saturation')?.value).toBe('0.00');
        expect(editor.field('Override material color')?.checked).toBe(false);
        editor.host.querySelector<HTMLButtonElement>('[aria-label="Reset saturation"]')!.click();
        await editor.fixture.whenStable();
        editor.apply.click();
        expect(editor.intents).toMatchObject([{kind: 'replace', component: {data: {material: null}}}]);
    });

    it('validates saturation in native component projections and hides it on animated meshes', async () => {
        const record = (saturation: unknown) => ({id: 'mesh', schema_version: 1, enabled: true, data: {
            kind: 'mesh_renderer', model_path: 'models/stone.glb', material: {base_color_factor: [1, 1, 1, 1], saturation},
        }});
        for (const value of [0, 0.5, 1, undefined]) expect(validComponentRecord(record(value))).toBe(true);
        for (const value of [null, Infinity, NaN, 1.1, -1, '1']) expect(validComponentRecord(record(value))).toBe(false);
        const editor = await setup(null, true);
        editor.fixture.componentRef.setInput('entities', [{key: 'stone', name: 'Stone', animator: {enabled: false}}]);
        await editor.fixture.whenStable();
        expect(editor.field('Saturation')).toBeNull();
    });

    it('authors an inherited PBR material using a catalog PNG mask and zero-valued factors', async () => {
        const editor = await setup(null, true);
        await editor.toggle('PBR material');
        await editor.set(editor.field('Metallic')!, '0');
        expect(editor.field('Roughness')?.value).toBe('');
        await editor.toggle('Weathering layer');
        expect(editor.apply.disabled).toBe(true);

        const picker = editor.host.querySelector<HTMLInputElement>('editor-pbr-material-fields input[role="combobox"]')!;
        picker.click();
        await editor.fixture.whenStable();
        const options = [...editor.host.querySelectorAll<HTMLElement>('editor-pbr-material-fields [role="option"]')];
        expect(options).toHaveLength(1);
        expect(options[0].textContent).toContain('Weather gradient');
        expect(options[0].textContent).toContain('textures/weather.PNG');
        picker.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
        await editor.fixture.whenStable();
        await editor.set(editor.field('Mask strength')!, '1.001');
        expect(editor.apply.disabled).toBe(true);
        expect(editor.host.querySelector('[role="status"].error')?.textContent).toContain('Mask strength must be');
        await editor.set(editor.field('Mask strength')!, '0');
        await editor.set(editor.host.querySelector('[aria-label="Weathering red"]')!, '0.25');
        editor.apply.click();

        expect(editor.intents).toMatchObject([{kind: 'replace', component: {data: {material: {
            base_color_factor: [1, 1, 1, 1], pbr: {metallic: 0, weathering: {mask_asset_id: maskId,
                base_color_linear: [0.25, 0.5, 0.5], strength: 0, metallic: 0, roughness: 0.8}},
        }}}}]);
        const intent = editor.intents[0];
        if (intent.kind !== 'replace' || intent.component.data.kind !== 'mesh_renderer') throw new Error('Expected material edit');
        expect(intent.component.data.material?.pbr).not.toHaveProperty('roughness');
    });

    it('restores the untinted legacy material when PBR-only settings are disabled', async () => {
        const editor = await setup({base_color_factor: [1, 1, 1, 1], pbr: {roughness: 0}}, true);
        expect(editor.field('Roughness')?.value).toBe('0.00');
        expect(editor.field('Override material color')?.checked).toBe(false);
        await editor.toggle('PBR material');
        editor.apply.click();
        expect(editor.intents).toMatchObject([{kind: 'replace', component: {data: {material: null}}}]);
    });
});

describe('Interactable Inspector', () => {
    async function setup() {
        const fixture = TestBed.createComponent(ComponentEditor);
        const host: HTMLElement = fixture.nativeElement;
        const intents: ComponentEditIntent[] = [];
        fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
        fixture.componentRef.setInput('types', [interactable]);
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('ownerKey', 'lever');
        fixture.componentRef.setInput('contextKey', 'main:lever');
        fixture.componentRef.setInput('gameActions', ['interact', 'inspect']);
        await fixture.whenStable();
        const button = (name: string) => Array.from(host.querySelectorAll('button'))
            .find(button => button.textContent.trim() === name)!;
        const field = (name: string) => Array.from(host.querySelectorAll('label'))
            .find(label => label.textContent.trim().startsWith(name))!.querySelector('input')!;
        const set = async (name: string, value: string) => {
            const input = field(name);
            input.value = value;
            input.dispatchEvent(new Event('input', {bubbles: true}));
            await fixture.whenStable();
        };
        return {fixture, host, intents, button, field, set};
    }

    it('reviews a pasted component before replacing the destination and retains its identity and enabled state', async () => {
        const panel = await setup();
        const source: ComponentRecord = {id: 'source', schema_version: 1, enabled: true,
            data: {kind: 'interactable', settings: {action: 'inspect', reach: 1.25}}};
        const target: ComponentRecord = {id: 'target', schema_version: 1, enabled: false,
            data: {kind: 'interactable', settings: {action: 'interact', reach: 1}}};
        panel.fixture.componentRef.setInput('components', [source]);
        await panel.fixture.whenStable();
        expect(panel.button('Paste values…').disabled).toBe(true);
        panel.button('Copy values').click();
        panel.fixture.componentRef.setInput('contextKey', 'main:door');
        panel.fixture.componentRef.setInput('ownerKey', 'door');
        panel.fixture.componentRef.setInput('components', [target]);
        await panel.fixture.whenStable();
        panel.button('Paste values…').click();
        await panel.fixture.whenStable();
        expect(panel.field('Reach').value).toBe('1.25');
        expect(panel.fixture.componentInstance.draftDirty()).toBe(true);
        expect(panel.intents).toEqual([]);
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([{kind: 'replace', expected: JSON.stringify(target),
            component: {...target, data: source.data}}]);
    });

    it('marks modified fields, restores defaults and validates pasted drafts before Apply', async () => {
        const panel = await setup();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        const row = panel.field('Reach').closest('editor-property')!;
        await panel.set('Reach', '1.00');
        expect(row.classList.contains('modified')).toBe(false);
        await panel.set('Reach', '3.5');
        expect(row.classList.contains('modified')).toBe(true);
        row.querySelector<HTMLButtonElement>('.more')!.click();
        await panel.fixture.whenStable();
        panel.button('Copy value').click();
        row.querySelector<HTMLButtonElement>('.reset')!.click();
        await panel.fixture.whenStable();
        expect(panel.field('Reach').value).toBe('1.00');
        expect(document.activeElement).toBe(panel.field('Reach'));
        expect(panel.button('Apply Component').disabled).toBe(false);
        expect(row.querySelector('.reset')).toBeNull();
        panel.button('Paste value').click();
        await panel.fixture.whenStable();
        expect(panel.field('Reach').value).toBe('3.50');
        expect(panel.button('Apply Component').disabled).toBe(true);
        expect(panel.intents).toEqual([]);
    });

    it('keeps scene references out of other documents and rejects unrelated component types', () => {
        const workspaceGeneration = signal(1);
        const snapshot = signal({active_scene_id: 'first'});
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {workspaceGeneration, snapshot}}]});
        const clipboard = TestBed.inject(InspectorClipboard);
        const source: ComponentRecord = {id: 'source', schema_version: 1, enabled: true,
            data: {kind: 'interactable', settings: {action: 'inspect', reach: 1.25}}};
        clipboard.copy(source);
        expect(clipboard.compatible(source)).toEqual(source);
        expect(clipboard.compatible({...source, data: {kind: 'mesh_renderer', model_path: 'hall.glb'}})).toBeNull();
        snapshot.set({active_scene_id: 'other'});
        expect(clipboard.compatible(source)).toBeNull();
        clipboard.copyProperty('interactable.reach', '2');
        workspaceGeneration.update(value => value + 1);
        expect(clipboard.property()).toBeNull();
    });

    it('filters the Add Component menu by keyboard, restores focus on Escape and opens the selected draft on Enter', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('types', [interactable, nativeBehavior]);
        await panel.fixture.whenStable();
        const add = panel.button('Add Component');
        const key = (input: HTMLInputElement, key: string) =>
            input.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles: true, cancelable: true}));
        add.click();
        await panel.fixture.whenStable();
        key(panel.host.querySelector('input[role="combobox"]')!, 'Escape');
        await panel.fixture.whenStable();
        expect(document.activeElement).toBe(add);
        expect(add.getAttribute('aria-expanded')).toBe('false');
        add.click();
        await panel.fixture.whenStable();
        const input = panel.host.querySelector<HTMLInputElement>('input[role="combobox"]')!;
        input.value = 'interact';
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await panel.fixture.whenStable();
        expect(panel.host.querySelectorAll('[role="option"]')).toHaveLength(1);
        key(input, 'ArrowDown');
        key(input, 'Enter');
        await panel.fixture.whenStable();
        expect(panel.field('Reach').value).toBe('1.00');
        expect(panel.intents).toEqual([]);
    });

    it('chooses Animator from the shared picker and explains an unavailable Controls Graph', async () => {
        const panel = await setup();
        const chosen: string[] = [];
        panel.fixture.componentInstance.specialistAttachmentRequested.subscribe(kind => chosen.push(kind));
        panel.fixture.componentRef.setInput('specialistAttachments', [
            {id: 'animator'}, {id: 'controls_graph', unavailableReason: 'Attach a Player Controller first.'},
        ]);
        await panel.fixture.whenStable();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        expect(document.activeElement).toBe(panel.host.querySelector('input[role="combobox"]'));
        await panel.fixture.whenStable();
        const options = Array.from(panel.host.querySelectorAll<HTMLElement>('[role="option"]'));
        const controls = options.find(option => option.textContent?.includes('Controls Graph'))!;
        expect(controls.textContent).toContain('Attach a Player Controller first.');
        expect(controls.getAttribute('aria-disabled')).toBe('true');
        options.find(option => option.textContent?.includes('Animator'))!.click();
        await panel.fixture.whenStable();
        expect(chosen).toEqual(['animator']);
        expect(panel.intents).toEqual([]);
    });

    it('authors projectile movement and impact settings from the Inspector', async () => {
        const panel = await setup();
        await openNativeBehavior(panel, 'projectile');
        await panel.set('Speed', '6');
        await panel.set('Lifetime (ticks)', '18');
        await panel.set('Particle count', '5');
        panel.button('Apply Component').click();
        expect(panel.intents).toMatchObject([{
            kind: 'add', component: {
                data: {
                    kind: 'native_behavior', behavior: {
                        kind: 'projectile', settings: {
                            speed: 6, lifetime_ticks: 18, collision_mask: 0xffff_ffff, impact: {count: 5},
                        }
                    },
                }
            }
        }]);
    });

    it('binds a projectile Prop to a semantic input in the Inspector', async () => {
        const panel = await setup();
        await openNativeBehavior(panel, 'projectile_launcher');
        await panel.set('Launch Input Action', 'throw');
        await panel.set('Projectile Prop path', 'props/orb.json');
        await panel.set('Maximum alive', '2');
        panel.button('Apply Component').click();
        expect(panel.intents).toMatchObject([{
            kind: 'add', component: {
                data: {
                    kind: 'native_behavior', behavior: {
                        kind: 'projectile_launcher', settings: {
                            action: 'throw', prefab_path: 'props/orb.json', max_alive: 2, spawn_offset: [0, 0, -0.5],
                        }
                    },
                }
            }
        }]);
    });

    async function openNativeBehavior(panel: Awaited<ReturnType<typeof setup>>, kind: string): Promise<void> {
        panel.fixture.componentRef.setInput('types', [nativeBehavior]);
        await panel.fixture.whenStable();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        const select = panel.host.querySelector<HTMLSelectElement>('.component-form select')!;
        select.value = kind;
        select.dispatchEvent(new Event('input', {bubbles: true}));
        select.dispatchEvent(new Event('change', {bubbles: true}));
        await panel.fixture.whenStable();
    }

    it('focuses the named draft and returns to Add Component on discard', async () => {
        const panel = await setup();
        const add = panel.button('Add Component');
        add.click();
        await panel.fixture.whenStable();

        const form = panel.host.querySelector<HTMLElement>('fieldset.component-form')!;
        expect(form.querySelector('legend')?.textContent).toBe('Add Interactable');
        expect(panel.host.querySelector<HTMLElement>('.component-list')?.hidden).toBe(true);
        expect(document.activeElement).toBe(form);

        panel.button('Discard Component Draft').click();
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('fieldset.component-form')).toBeNull();
        expect(panel.host.querySelector<HTMLElement>('.component-list')?.hidden).toBe(false);
        expect(document.activeElement).toBe(add);
        expect(panel.intents).toEqual([]);
    });

    it('waits for the applied edit to settle before restoring focus to the opener', async () => {
        const panel = await setup();
        const add = panel.button('Add Component');
        add.click();
        await panel.fixture.whenStable();
        panel.button('Apply Component').click();

        panel.fixture.componentRef.setInput('pending', true);
        panel.fixture.componentRef.setInput('acknowledged', 1);
        await panel.fixture.whenStable();
        expect(add.disabled).toBe(true);
        expect(panel.host.querySelector('fieldset.component-form')).not.toBeNull();

        panel.fixture.componentRef.setInput('editable', false);
        panel.fixture.componentRef.setInput('pending', false);
        await panel.fixture.whenStable();
        expect(add.disabled).toBe(true);
        expect(panel.host.querySelector('fieldset.component-form')).not.toBeNull();

        panel.fixture.componentRef.setInput('editable', true);
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('fieldset.component-form')).toBeNull();
        expect(document.activeElement).toBe(add);
    });

    it('returns to the Components heading after an edit if its opener was removed', async () => {
        const panel = await setup();
        const component: ComponentRecord = {
            id: 'interact', schema_version: 1, enabled: true,
            data: {kind: 'interactable', settings: {action: 'interact', reach: 1}}
        };
        panel.fixture.componentRef.setInput('components', [component]);
        await panel.fixture.whenStable();

        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Interactable"]')!.click();
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('fieldset.component-form legend')?.textContent).toBe('Edit Interactable');
        panel.button('Apply Component').click();
        panel.fixture.componentRef.setInput('components', []);
        panel.fixture.componentRef.setInput('acknowledged', 1);
        await panel.fixture.whenStable();

        expect(panel.host.querySelector('fieldset.component-form')).toBeNull();
        expect(document.activeElement).toBe(panel.host.querySelector('.components h3'));
        expect(panel.intents).toHaveLength(1);
    });

    it('submits one typed record with the authored action and reach', async () => {
        const panel = await setup();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        expect(Array.from(panel.host.querySelectorAll('datalist option'), option => option.getAttribute('value')))
            .toEqual(['interact', 'inspect']);
        await panel.set('Game action ID', 'inspect');
        await panel.set('Reach (metres)', '1.25');
        panel.button('Apply Component').click();
        await panel.fixture.whenStable();
        expect(panel.intents).toEqual([expect.objectContaining({
            kind: 'add', expected: null, component: expect.objectContaining({
                schema_version: 1,
                enabled: true,
                data: {kind: 'interactable', settings: {action: 'inspect', reach: 1.25}},
            }),
        })]);
    });

    it('replaces a reviewed model with its catalog identity and preserves material', async () => {
        const panel = await setup();
        const material = {base_color_factor: [0.4, 0.5, 0.6, 1] as const};
        const mesh: ComponentRecord = {id: 'mesh', schema_version: 1, enabled: true,
            data: {kind: 'mesh_renderer', model_path: 'missing.glb', mesh_index: 3, material}};
        panel.fixture.componentRef.setInput('components', [mesh]);
        panel.fixture.componentRef.setInput('models', [
            {name: 'Replacement Cube', path: 'models/cube.glb', asset_id: 'cube-id', kind: 'model'},
            {name: 'Bell', path: 'audio/bell.wav', asset_id: 'bell-id', kind: 'audio_clip'},
        ]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Mesh Renderer"]')!.click();
        await panel.fixture.whenStable();
        expect(panel.host.textContent).toContain('Missing target: missing.glb');
        panel.host.querySelector<HTMLInputElement>('.component-form input[role="combobox"]')!.click();
        await panel.fixture.whenStable();
        const options = Array.from(panel.host.querySelectorAll<HTMLElement>('[role="option"]'));
        expect(options.some(option => option.textContent?.includes('Bell'))).toBe(false);
        options.find(option => option.textContent?.includes('Replacement Cube'))!.click();
        await panel.fixture.whenStable();
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([{kind: 'replace', expected: JSON.stringify(mesh), component: {
            ...mesh, data: {
                kind: 'mesh_renderer', model_path: 'models/cube.glb', asset_id: 'cube-id', mesh_index: null, material,
            },
        }}]);
    });

    it('keeps an existing mesh index until an author explicitly selects a stable mesh', async () => {
        const panel = await setup();
        const meshId = '41111111-4111-4111-8111-411111111111';
        const existing: ComponentRecord = {id: 'mesh', schema_version: 1, enabled: true, data: {
            kind: 'mesh_renderer', model_path: 'models/tower.glb', asset_id: 'tower-id', mesh_index: 3,
        }};
        panel.fixture.componentRef.setInput('components', [existing]);
        panel.fixture.componentRef.setInput('models', [{
            name: 'Tower', path: 'models/tower.glb', asset_id: 'tower-id',
            meshes: [{id: meshId, index: 8, name: 'Roof'}],
        }]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Mesh Renderer"]')!.click();
        await panel.fixture.whenStable();
        expect(panel.field('Mesh index').value).toBe('3');
        panel.button('Apply Component').click();
        const legacyEdit = panel.intents[0];
        const legacy = legacyEdit?.kind === 'replace' ? legacyEdit.component : undefined;
        expect(legacy?.data).toEqual({...existing.data, material: null});

        const picker = panel.host.querySelector<HTMLInputElement>('input[placeholder="Find a mesh…"]')!;
        expect(picker.value).toBe('Use mesh index');
        picker.click();
        await panel.fixture.whenStable();
        const roof = [...panel.host.querySelectorAll<HTMLElement>('[aria-label="Mesh results"] [role="option"]')]
            .find(option => option.textContent.trim() === 'Roof (8)')!;
        roof.click();
        await panel.fixture.whenStable();
        expect(picker.value).toBe('Roof (8)');
        panel.button('Apply Component').click();
        const stableEdit = panel.intents[1];
        const stable = stableEdit?.kind === 'replace' ? stableEdit.component : undefined;
        expect(stable?.data).toEqual({...existing.data, mesh_index: 8, mesh_id: meshId, material: null});
        expect(validComponentRecord(stable)).toBe(true);
    });

    it('edits Point Light settings through the same object component Inspector', async () => {
        const panel = await setup();
        const light: ComponentRecord = {id: 'lamp', schema_version: 1, enabled: true, data: {
            kind: 'light', settings: {kind: 'point', color: [1, 0.75, 0.5], intensity: 1, range: 8},
        }};
        panel.fixture.componentRef.setInput('components', [light]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Light"]')!.click();
        await panel.fixture.whenStable();
        await panel.set('Intensity', '2.5');
        await panel.set('Range (metres)', '12');
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([{kind: 'replace', expected: JSON.stringify(light), component: {
            ...light, data: {kind: 'light', settings: {kind: 'point', color: [1, 0.75, 0.5], intensity: 2.5, range: 12}},
        }}]);
    });

    it('opens a local particle preview only on demand and releases it on close', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('components', [{
            id: 'mist', schema_version: 1, enabled: true,
            data: {kind: 'particle_emitter', settings: DEFAULT_PARTICLE_EMITTER},
        }]);
        await panel.fixture.whenStable();
        const preview = panel.host.querySelector<HTMLElement>('editor-particle-inspector-preview')!;
        const press = async (name: string) => {
            [...preview.querySelectorAll('button')].find(button => button.textContent.includes(name))!.click();
            await panel.fixture.whenStable();
        };
        expect(preview.querySelector('canvas')).toBeNull();
        await press('Preview particles');
        expect(preview.querySelector('canvas')).not.toBeNull();
        await press('Pause preview');
        expect(preview.textContent).toContain('Resume preview');
        await press('Restart preview');
        expect(preview.textContent).toContain('Pause preview');
        await press('Close preview');
        expect(preview.querySelector('canvas')).toBeNull();
    });

    it('turns off environment time on a saved emitter without writing a default flag', async () => {
        const panel = await setup();
        const emitter: ComponentRecord = {
            id: 'mist', schema_version: 1, enabled: true,
            data: {kind: 'particle_emitter', settings: {...DEFAULT_PARTICLE_EMITTER, environment_time: true}},
        };
        panel.fixture.componentRef.setInput('components', [emitter]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Particle Emitter"]')!.click();
        await panel.fixture.whenStable();
        const toggle = [...panel.host.querySelectorAll('label')].find(label =>
            label.textContent.includes('Use environment time'))!.querySelector('input')!;
        expect(toggle.checked).toBe(true);
        toggle.click();
        await panel.fixture.whenStable();
        panel.button('Apply Component').click();
        const intent = panel.intents[0];
        if (intent?.kind !== 'replace' || intent.component.data.kind !== 'particle_emitter') throw new Error('Expected emitter edit');
        expect(intent.component.data.settings).toStrictEqual(DEFAULT_PARTICLE_EMITTER);
    });

    it('saves a disc radius through the compact Particle Emitter inspector', async () => {
        const panel = await setup();
        const emitter: ComponentRecord = {
            id: 'mist', schema_version: 1, enabled: true,
            data: {kind: 'particle_emitter', settings: DEFAULT_PARTICLE_EMITTER}
        };
        panel.fixture.componentRef.setInput('components', [emitter]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Particle Emitter"]')!.click();
        await panel.fixture.whenStable();
        const shape = [...panel.host.querySelectorAll('select')].find(select =>
            [...select.options].some(option => option.value === 'disc'))!;
        expect(shape.value).toBe('point');
        shape.value = 'disc';
        shape.dispatchEvent(new Event('input', {bubbles: true}));
        await panel.fixture.whenStable();
        await panel.set('Radius (m)', '12.75');
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([{
            kind: 'replace', expected: JSON.stringify(emitter), component: {
                ...emitter,
                data: {kind: 'particle_emitter', settings: {...DEFAULT_PARTICLE_EMITTER, spawn_radius: 12.75}},
            }
        }]);
    });

    it('saves object-space movement and downward emission from the Inspector', async () => {
        const panel = await setup();
        const emitter: ComponentRecord = {
            id: 'mist', schema_version: 1, enabled: true,
            data: {kind: 'particle_emitter', settings: DEFAULT_PARTICLE_EMITTER},
        };
        panel.fixture.componentRef.setInput('components', [emitter]);
        await panel.fixture.whenStable();
        panel.host.querySelector<HTMLButtonElement>('button[aria-label="Edit Particle Emitter"]')!.click();
        await panel.fixture.whenStable();

        const form = panel.host.querySelector('.component-form')!;
        const choose = async (label: string, value: string) => {
            const select = [...form.querySelectorAll('label')].find(field =>
                field.textContent.includes(label))!.querySelector('select')!;
            select.value = value;
            select.dispatchEvent(new Event('input', {bubbles: true}));
            await panel.fixture.whenStable();
        };
        await choose('Simulation Space', 'object');
        await choose('Launch Direction', 'down');
        expect(form.textContent).toContain('Particles move and rotate with the emitter.');
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([{
            kind: 'replace', expected: JSON.stringify(emitter), component: {
                ...emitter, data: {
                    kind: 'particle_emitter', settings: {
                        ...DEFAULT_PARTICLE_EMITTER, simulation_space: 'object', emission_direction: 'down',
                    }
                },
            }
        }]);
    });

    it('attaches a Box from the catalog without treating a plane mesh as its collision shape', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('types', [{
            type_id: 'engine.collider', kind: 'collider', label: 'Collider', description: 'Collision shape',
            max_per_object: 1,
        }]);
        const box = {kind: 'box', half_extents: [0.5, 0.05, 0.5], offset: [0, -0.05, 0]};
        panel.fixture.componentRef.setInput('initialCollider', box);
        await panel.fixture.whenStable();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        expect(panel.host.querySelector<HTMLSelectElement>('.component-form select')!.value).toBe('box');
        panel.button('Apply Component').click();
        expect(panel.intents).toEqual([expect.objectContaining({kind: 'add', component: expect.objectContaining({
            data: {kind: 'collider', collider: box},
        })})]);
    });

    it('keeps invalid input in a draft until selection changes', async () => {
        const panel = await setup();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        await panel.set('Reach (metres)', '3.5');
        expect(panel.button('Apply Component').disabled).toBe(true);
        expect(panel.host.textContent).toContain('Reach must be positive');
        panel.button('Discard Component Draft').click();
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('.component-form')).toBeNull();
        panel.button('Add Component').click();
        await panel.fixture.whenStable();
        panel.fixture.componentRef.setInput('contextKey', 'main:other');
        await panel.fixture.whenStable();
        expect(panel.host.querySelector('.component-form')).toBeNull();
        expect(panel.intents).toEqual([]);
    });

    it('keeps a focused component action stable through snapshot reorder and shows its saved status', async () => {
        const panel = await setup();
        const interaction: ComponentRecord = {
            id: 'interaction', schema_version: 1, enabled: true,
            data: {kind: 'interactable', settings: {action: 'inspect', reach: 1.25}},
        };
        const mesh: ComponentRecord = {
            id: 'mesh', schema_version: 1, enabled: true,
            data: {kind: 'mesh_renderer', model_path: 'props/lever.glb'},
        };
        panel.fixture.componentRef.setInput('components', [mesh, interaction]);
        await panel.fixture.whenStable();

        const card = panel.host.querySelector<HTMLElement>('[data-reference-component="interaction"]')!;
        const edit = card.querySelector<HTMLButtonElement>('button[aria-label="Edit Interactable"]')!;
        expect(card.querySelector('.component-state')?.textContent?.trim()).toBe('Enabled');
        expect(card.querySelector('.binding')?.textContent?.trim()).toBe('inspect · 1.25 m');
        expect(panel.host.querySelector('[data-reference-component="mesh"] .binding')?.textContent).toContain('props/lever.glb');
        edit.focus();
        panel.fixture.componentRef.setInput('components', [{...interaction, enabled: false}, mesh]);
        await panel.fixture.whenStable();

        expect(document.activeElement).toBe(edit);
        expect(panel.host.querySelector('[data-reference-component="interaction"]')).toBe(card);
        expect(card.querySelector('.component-state')?.textContent?.trim()).toBe('Disabled');
        const more = card.querySelector<HTMLElement>('summary')!;
        expect(more.getAttribute('aria-label')).toBe('More actions for Interactable');
        more.focus();
        expect(document.activeElement).toBe(more);
        more.click();
        expect(card.querySelector('details')?.open).toBe(true);
        card.querySelector<HTMLButtonElement>('button[aria-label="Enable Interactable"]')!.click();
        expect(panel.intents).toEqual([{kind: 'enabled', component_id: 'interaction', enabled: true,
            expected: JSON.stringify({...interaction, enabled: false})}]);
    });

    it('shows the prefab source value and excludes native instance edit intents', async () => {
        const panel = await setup();
        const component = {
            id: 'interaction', schema_version: 1, enabled: true,
            data: {kind: 'interactable', settings: {action: 'interact', reach: 1.25}}
        };
        expect(validComponentRecord(component)).toBe(true);
        expect(validComponentRecord({
            ...component, data: {
                ...component.data,
                settings: {...component.data.settings, reach: 1e-100}
            }
        })).toBe(false);
        panel.fixture.componentRef.setInput('components', [component]);
        panel.fixture.componentRef.setInput('interactablePinned', true);
        await panel.fixture.whenStable();
        expect(panel.host.textContent).toContain('1.25 m');
        expect(panel.host.textContent).toContain('Edit the Prop source');
        expect(panel.host.querySelector('[aria-label="Edit Interactable"]')).toBeNull();
        expect(panel.button('Add Component').disabled).toBe(true);
    });
});
