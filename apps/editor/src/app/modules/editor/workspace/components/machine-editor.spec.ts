import { TestBed } from '@angular/core/testing';
import axe from 'axe-core';
import {
	defaultMachine,
	MACHINE_DESCRIPTOR,
	validMachineDescriptor,
	machineError,
	type MachineDefinition,
} from '../../../../core/editor/state-machine.models';
import {
	validComponentViews,
	type ComponentTypeDescriptor,
} from '../../../../core/editor/editor-components';
import { componentDraft, componentFromDraft } from './component-draft';
import { ComponentEditor, type ComponentEditIntent } from './component-editor';
import {EditorService} from '../../../../core/editor/editor.service';

const box = {
	kind: 'box' as const,
	half_extents: [0.5, 0.5, 0.5] as const,
	offset: [0, 0, 0] as const,
};
const types: ComponentTypeDescriptor[] = [
	{
		type_id: 'engine.native_behavior',
		kind: 'native_behavior',
		label: 'Native Behavior',
		description: 'Tables and native rules.',
		max_per_object: 8,
	},
	{
		type_id: 'engine.character_controller',
		kind: 'character_controller',
		label: 'Character Controller',
		description: 'Grounded box body.',
		max_per_object: 1,
	},
];
function button(root: HTMLElement, name: string): HTMLButtonElement {
	return [...root.querySelectorAll('button')].find((item) => item.textContent?.trim() === name)!;
}
function field(root: HTMLElement, label: string): HTMLInputElement | HTMLSelectElement {
	return [...root.querySelectorAll('label')]
		.find((item) => item.firstChild?.textContent?.trim() === label)!
		.querySelector('input,select')!;
}
function change(root: HTMLElement, label: string, value: string): void {
	const element = field(root, label);
	element.value = value;
	element.dispatchEvent(new Event('input'));
	if (element instanceof HTMLSelectElement) element.dispatchEvent(new Event('change'));
}

describe('state-machine authoring', () => {
	it('accepts the supported native descriptor and rejects changed definition limits', () => {
		expect(validMachineDescriptor(MACHINE_DESCRIPTOR)).toBe(true);
		expect(MACHINE_DESCRIPTOR.action_kinds).toContain('set_material_float');
		expect(MACHINE_DESCRIPTOR.action_kinds).toContain('set_environment_scale');
		expect(MACHINE_DESCRIPTOR.action_kinds).toContain('set_surface_height');
		expect(MACHINE_DESCRIPTOR.action_kinds).toContain('set_light');
		expect(validMachineDescriptor({...MACHINE_DESCRIPTOR, action_kinds: MACHINE_DESCRIPTOR.action_kinds.slice(0, -1)})).toBe(false);
		expect(validMachineDescriptor({...MACHINE_DESCRIPTOR, max_states: 64})).toBe(false);
		expect(validMachineDescriptor({...MACHINE_DESCRIPTOR, signals: ['invented']})).toBe(false);
	});
	it('rejects invalid sensor IDs and unsupported or out-of-range material transitions', () => {
		const input = {id: 'near', actor: 'actor', sensor: 'sensor', signal: 'activated'};
		const entry = {kind: 'set_material_float', entity: 'stone', parameter: 'saturation', value: 0, duration_ticks: 0};
		const machine = (changes: object = {}) => ({
			...defaultMachine(), inputs: [input], states: [{id: 'ready', transitions: [], on_enter: [{...entry, ...changes}]}],
		});
		expect(machineError(machine())).toBeNull();
		expect(machineError(machine({value: 1, duration_ticks: 1_000_000}))).toBeNull();
		expect(machineError(machine({parameter: 'other'}))).toContain('supported material parameter');
		for (const change of [{entity: ''}, {value: true}, {value: NaN}, {value: -1}, {value: 1.1},
			{duration_ticks: Infinity}, {duration_ticks: -1}, {duration_ticks: 0.5}, {duration_ticks: 1_000_001}]) {
			expect(machineError(machine(change))).toContain('saturation');
		}
		for (const action of ['', 'bad name', null, 42]) {
			expect(machineError({...machine(), inputs: [{...input, action}]})).toContain('Game action ID');
		}
	});
	it('uses the same scalar bounds for every material entry action', () => {
		const machine = (parameter: string, value: unknown) => ({...defaultMachine(), states: [{
			id: 'ready', transitions: [], on_enter: [{kind: 'set_material_float', parameter, entity: 'wall', value, duration_ticks: 12}],
		}]});
		for (const [name, max] of Object.entries({saturation: 1, texture_contribution: 1, normal_strength: 2,
			emission_intensity: 16, dissolve: 1, transparency: 1, displacement: 2, reflection: 1})) {
			expect(machineError(machine(name, 0))).toBeNull();
			expect(machineError(machine(name, max))).toBeNull();
			for (const invalid of [-0.1, max + 0.1, Infinity, '1']) expect(machineError(machine(name, invalid))).not.toBeNull();
		}
		expect(machineError(machine('saturation_mask', 1))).toContain('supported material parameter');
	});
	it('validates the light output limits and three linear RGB channels', () => {
		const machine = (changes: object) => ({...defaultMachine(), states: [{
			id: 'ready', transitions: [], on_enter: [{
				kind: 'set_light', entity: 'lamp', enabled: false, intensity: 0, color: [0, 0.5, 1], ...changes,
			}],
		}]});
		expect(machineError(machine({}))).toBeNull();
		expect(machineError(machine({enabled: true, intensity: 1_000_000}))).toBeNull();
		for (const invalid of [{entity: ''}, {enabled: 1}, {intensity: -1}, {intensity: 1000001}, {intensity: NaN},
			{color: [0, 1]}, {color: [1, 1, 1, 1]}, {color: [2, 0, 1]}, {color: [0, -1, 1]}, {color: [1, 1, '0']}]) {
			expect(machineError(machine(invalid))).toContain('linear RGB');
		}
	});
	it('targets existing lights on active objects and preserves the authored light while drafting an entry action', async () => {
		const fixture = TestBed.createComponent(ComponentEditor);
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		const light = {id: 'light', enabled: false, settings: {kind: 'point', color: [1, 0.25, 0], intensity: 4, range: 12}};
		const objects = [{key: 'lamp', name: 'Lamp', light}, {key: 'stone', name: 'Stone'},
			{key: 'inactive', name: 'Inactive', active: false, light}];
		fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
		fixture.componentRef.setInput('components', [{id: 'logic', schema_version: 1, enabled: true,
			data: {kind: 'native_behavior', behavior: {kind: 'state_machine', definition: defaultMachine()}}}]);
		fixture.componentRef.setInput('types', types);
		fixture.componentRef.setInput('editable', true);
		fixture.componentRef.setInput('ownerKey', 'stone');
		fixture.componentRef.setInput('entities', objects);
		await fixture.whenStable();
		root.querySelector<HTMLButtonElement>('[aria-label="Edit State Machine"]')!.click();
		await fixture.whenStable();
		button(root, 'Add entry action').click();
		await fixture.whenStable();
		change(root, 'Entry action', 'set_light');
		await fixture.whenStable();
		const apply = button(root, 'Apply Component');
		expect(apply.disabled).toBe(true);
		root.querySelector<HTMLInputElement>('editor-machine-action input[role="combobox"]')!.click();
		await fixture.whenStable();
		const options = root.querySelectorAll<HTMLElement>('editor-machine-action [role="option"]');
		expect(options).toHaveLength(1);
		options[0].click();
		await fixture.whenStable();
		expect(Number(field(root, 'Light intensity').value)).toBe(4);
		expect(Number(field(root, 'Linear green').value)).toBe(0.25);
		change(root, 'Linear blue', '2');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		change(root, 'Linear blue', '0.75');
		await fixture.whenStable();
		change(root, 'Light intensity', '8');
		await fixture.whenStable();
		fixture.componentRef.setInput('entities', [{key: 'lamp', name: 'Lamp'}]);
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		fixture.componentRef.setInput('entities', objects);
		await fixture.whenStable();
		apply.click();
		expect(intents).toMatchObject([{kind: 'replace', component: {data: {behavior: {definition: {
			states: [{on_enter: [{kind: 'set_light', entity: 'lamp', enabled: true, intensity: 8, color: [1, 0.25, 0.75]}]}],
		}}}}}]);
		expect(light.settings.color).toEqual([1, 0.25, 0]);
	});
	it('requires finite total height in world units and a named entity', () => {
		const machine = (height: unknown, entity = 'floor') => ({...defaultMachine(), states: [{
			id: 'ready', transitions: [], on_enter: [{kind: 'set_surface_height', entity, height}],
		}]});
		for (const value of [0.001, 1, 10000]) expect(machineError(machine(value))).toBeNull();
		for (const value of [-1, 0, 0.0009, 10001, Infinity, NaN, '3', null])
			expect(machineError(machine(value))).toContain('surface height');
		expect(machineError(machine(1, ''))).toContain('surface height');
	});
	it('offers only unrotated root solids and rechecks the surface before applying', async () => {
		const transform = {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]} as const;
		const floor = {key: 'floor', name: 'Floor', transform, collider: box, model_path: 'floor.glb'};
		const entities = [
			floor, {...floor, key: 'body'}, {...floor, key: 'inactive', active: false},
			{...floor, key: 'offset', transform: {...transform, rotation: [0, 0.1, 0]}},
			{...floor, key: 'inverted', transform: {...transform, scale: [-1, 1, 1]}},
			{...floor, key: 'sensor', collider: {...box, interaction: {sensor: true, layers: 1, mask: 1}}},
			{...floor, key: 'no-collision', collision_enabled: false},
			{...floor, key: 'group'}, {...floor, key: 'dependent', parent: 'group'},
			{...floor, key: 'controlled', character_controller: {enabled: false}},
		];
		TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
			snapshot: () => ({active_scene_id: 'hall', document: {entities},
				project: {rigid_body_scenes: [{scene_id: 'hall', bodies: [{entity: 'body'}]}]}}),
		}}]});
		const fixture = TestBed.createComponent(ComponentEditor);
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
		fixture.componentRef.setInput('components', [{id: 'logic', schema_version: 1, enabled: true,
			data: {kind: 'native_behavior', behavior: {kind: 'state_machine', definition: defaultMachine()}}}]);
		fixture.componentRef.setInput('types', types);
		fixture.componentRef.setInput('editable', true);
		fixture.componentRef.setInput('ownerKey', 'floor');
		fixture.componentRef.setInput('entities', entities);
		await fixture.whenStable();
		root.querySelector<HTMLButtonElement>('[aria-label="Edit State Machine"]')!.click();
		await fixture.whenStable();
		button(root, 'Add entry action').click();
		await fixture.whenStable();
		change(root, 'Entry action', 'set_surface_height');
		await fixture.whenStable();
		const apply = button(root, 'Apply Component');
		expect(apply.disabled).toBe(true);
		root.querySelector<HTMLInputElement>('editor-machine-action input[role="combobox"]')!.click();
		await fixture.whenStable();
		const options = root.querySelectorAll<HTMLElement>('editor-machine-action [role="option"]');
		expect(options).toHaveLength(1);
		options[0].click();
		await fixture.whenStable();
		change(root, 'Surface height (world units)', '0');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		change(root, 'Surface height (world units)', '0.001');
		await fixture.whenStable();
		expect(apply.disabled).toBe(false);
		fixture.componentRef.setInput('entities', [{...floor, parent: 'group'}]);
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		fixture.componentRef.setInput('entities', entities);
		await fixture.whenStable();
		apply.click();
		expect(intents).toMatchObject([{kind: 'replace', component: {data: {behavior: {definition: {
			states: [{on_enter: [{kind: 'set_surface_height', entity: 'floor', height: 0.001}]}],
		}}}}}]);
	});
	it('requires an integer environment scale in thousandths with no target', () => {
		const machine = (scale_milli: unknown, extra = {}) => ({...defaultMachine(), states: [{
			id: 'ready', transitions: [], on_enter: [{kind: 'set_environment_scale', scale_milli, ...extra}],
		}]});
		for (const value of [0, 1, 255, 1000]) expect(machineError(machine(value))).toBeNull();
		for (const value of [-1, 0.5, 1001, NaN, Infinity, null, true, '500'])
			expect(machineError(machine(value))).toContain('environment speed');
		expect(machineError(machine(500, {entity: 'actor'}))).toContain('environment speed');
	});
	it('authors a global environment speed without an entity reference', async () => {
		const fixture = TestBed.createComponent(ComponentEditor);
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
		fixture.componentRef.setInput('components', [{id: 'logic', schema_version: 1, enabled: true,
			data: {kind: 'native_behavior', behavior: {kind: 'state_machine', definition: defaultMachine()}}}]);
		fixture.componentRef.setInput('types', types);
		fixture.componentRef.setInput('editable', true);
		fixture.componentRef.setInput('ownerKey', 'clock');
		await fixture.whenStable();
		root.querySelector<HTMLButtonElement>('[aria-label="Edit State Machine"]')!.click();
		await fixture.whenStable();
		button(root, 'Add entry action').click();
		await fixture.whenStable();
		change(root, 'Entry action', 'set_environment_scale');
		await fixture.whenStable();
		expect(root.querySelector('editor-machine-action [role="combobox"]')).toBeNull();
		expect(field(root, 'Environment speed (0–1)').value).toBe('1');
		const apply = button(root, 'Apply Component');
		for (const invalid of ['-0.01', '0.0001', '1.001', '']) {
			change(root, 'Environment speed (0–1)', invalid);
			await fixture.whenStable();
			expect(apply.disabled).toBe(true);
		}
		change(root, 'Environment speed (0–1)', '0.375');
		await fixture.whenStable();
		expect(apply.disabled).toBe(false);
		apply.click();
		expect(intents).toMatchObject([{kind: 'replace', component: {data: {behavior: {definition: {
			states: [{on_enter: [{kind: 'set_environment_scale', scale_milli: 375}]}],
		}}}}}]);
	});
	it('authors a local action and a two-second material transition using the project rate', async () => {
		TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
			snapshot: () => ({project: {fixed_hz: 50}}),
		}}]});
		const fixture = TestBed.createComponent(ComponentEditor);
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		fixture.componentInstance.actionRequested.subscribe(intent => intents.push(intent));
		const input = {id: 'near', actor: 'player', sensor: 'sensor', signal: 'activated'};
		const definition = {...defaultMachine(), inputs: [input]};
		fixture.componentRef.setInput('components', [{id: 'logic', schema_version: 1, enabled: true,
			data: {kind: 'native_behavior', behavior: {kind: 'state_machine', definition}}}]);
		fixture.componentRef.setInput('types', types);
		fixture.componentRef.setInput('editable', true);
		fixture.componentRef.setInput('ownerKey', 'stone');
		fixture.componentRef.setInput('gameActions', ['restore']);
		const objects = [{key: 'player', name: 'Player'}, {key: 'sensor', name: 'Sensor'},
			{key: 'stone', name: 'Stone', model_path: 'stone.glb'}];
		fixture.componentRef.setInput('entities', objects);
		await fixture.whenStable();
		root.querySelector<HTMLButtonElement>('[aria-label="Edit State Machine"]')!.click();
		await fixture.whenStable();
		const apply = button(root, 'Apply Component');
		expect(field(root, 'Game action ID').value).toBe('');
		expect(root.querySelector('datalist option[value="restore"]')).toBeTruthy();
		change(root, 'Game action ID', 'bad name');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		change(root, 'Game action ID', 'restore');
		await fixture.whenStable();
		expect(apply.disabled).toBe(false);
		button(root, 'Add entry action').click();
		await fixture.whenStable();
		change(root, 'Entry action', 'set_material_float');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		const picker = root.querySelector<HTMLInputElement>('editor-machine-action input[role="combobox"]')!;
		picker.click();
		await fixture.whenStable();
		const options = root.querySelectorAll<HTMLElement>('editor-machine-action [role="option"]');
		expect(options).toHaveLength(1);
		options[0].click();
		await fixture.whenStable();
		expect(field(root, 'Duration (seconds)').value).toBe('0.00');
		expect(apply.disabled).toBe(false);
		change(root, 'Duration (seconds)', '-0.01');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		change(root, 'Duration (seconds)', '2');
		await fixture.whenStable();
		change(root, 'Material parameter', 'emission_intensity');
		await fixture.whenStable();
		change(root, 'Target emission intensity', '16.1');
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		change(root, 'Target emission intensity', '16');
		await fixture.whenStable();
		expect(apply.disabled).toBe(false);
		// Switching channels must discard the pending input even without a change or blur.
		change(root, 'Material parameter', 'dissolve');
		await fixture.whenStable();
		expect(field(root, 'Target dissolve').value).toBe('0.00');
		change(root, 'Material parameter', 'saturation');
		await fixture.whenStable();
		const saturation = field(root, 'Target saturation');
		expect(saturation.value).toBe('1.00');
		saturation.focus();
		change(root, 'Target saturation', '0.746');
		await fixture.whenStable();
		expect(saturation.value).toBe('0.746');
		saturation.dispatchEvent(new Event('change', {bubbles: true}));
		saturation.blur();
		await fixture.whenStable();
		expect(saturation.value).toBe('0.75');
		expect(root.textContent).toContain('100 simulation ticks at 50 Hz');
		fixture.componentRef.setInput('entities', objects.map(object => ({...object, model_path: '__no_mesh__'})));
		await fixture.whenStable();
		expect(apply.disabled).toBe(true);
		fixture.componentRef.setInput('entities', objects);
		await fixture.whenStable();
		const report = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
		expect(report.violations.map(item => item.id)).toEqual([]);
		apply.click();
		expect(intents).toMatchObject([{kind: 'replace', component: {data: {behavior: {definition: {
			inputs: [{...input, action: 'restore'}], states: [{on_enter: [
				{kind: 'set_material_float', parameter: 'saturation', value: 0.75, duration_ticks: 100, entity: 'stone'},
			]}],
		}}}}}]);
		expect(definition.inputs[0]).not.toHaveProperty('action');
		expect(definition.states[0].on_enter).toEqual([]);
	});
	it('rejects ambiguous transitions, missing destinations, invalid timers and duplicate sensor IDs', () => {
		const base = defaultMachine();
		const machine = (transitions: unknown[]) => ({
			...base,
			states: [{ ...base.states[0], transitions }],
		});
		expect(
			machineError(
				machine([{ when: { kind: 'signal', signal: 'activated', source: null }, next: 'missing' }]),
			),
		).toContain('destinations');
		expect(
			machineError(machine([{ when: { kind: 'after_ticks', ticks: 0 }, next: 'ready' }])),
		).toContain('Timers');
		expect(
			machineError(
				machine([
					{ when: { kind: 'signal', signal: 'activated', source: null }, next: 'ready' },
					{
						when: {
							kind: 'signal',
							signal: 'activated',
							source: { entity: 'door', component: 'logic' },
						},
						next: 'ready',
					},
				]),
			),
		).toContain('overlapping');
		expect(
			machineError({
				...base,
				inputs: [
					{ id: 'touch', actor: 'actor', sensor: 'sensor', signal: 'activated' },
					{ id: 'touch', actor: 'actor', sensor: 'sensor', signal: 'reset' },
				],
			}),
		).toContain('unique');
		expect(
			machineError(machine([{ when: { kind: 'after_ticks', ticks: 1 }, next: 'ready' }])),
		).toBeNull();
	});
	it('keeps draft tables isolated and rejects references removed before Apply', () => {
		const draft = componentDraft('native_behavior', 'logic', 'door');
		draft.behavior_kind = 'state_machine';
		draft.machine = {
			...defaultMachine(),
			inputs: [{ id: 'touch', actor: 'actor', sensor: 'sensor', signal: 'activated' }],
		};
		expect(() => componentFromDraft(draft, box, [{ key: 'actor', name: 'Actor' }], [])).toThrow(
			'existing sensor',
		);
		const record = componentFromDraft(
			draft,
			box,
			[
				{ key: 'actor', name: 'Actor' },
				{ key: 'sensor', name: 'Sensor' },
			],
			[],
		);
		expect(validComponentViews([record])).toBe(true);
		if (record.data.kind !== 'native_behavior' || record.data.behavior.kind !== 'state_machine')
			throw new Error('Wrong component');
		expect(record.data.behavior.definition).not.toBe(draft.machine);
	});
	it('edits a table locally, emits one complete Apply, and discards without another command', async () => {
		const fixture = TestBed.createComponent(ComponentEditor);
		fixture.componentRef.setInput('types', types);
		fixture.componentRef.setInput('editable', true);
		fixture.componentRef.setInput('ownerKey', 'door');
		fixture.componentRef.setInput('entities', [{ key: 'door', name: 'Door' }]);
		await fixture.whenStable();
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		fixture.componentInstance.actionRequested.subscribe((event) => intents.push(event));
		button(root, 'Add Component').click();
		await fixture.whenStable();
		Array.from(root.querySelectorAll<HTMLElement>('[role="option"]'))
			.find(option => option.textContent?.includes('Native Behavior'))!.click();
		await fixture.whenStable();
		change(root, 'Native behavior', 'state_machine');
		await fixture.whenStable();
		change(root, 'State ID', 'closed');
		await fixture.whenStable();
		button(root, 'Add transition').click();
		await fixture.whenStable();
		change(root, 'When', 'after_ticks');
		await fixture.whenStable();
		change(root, 'Delay (ticks)', '180');
		await fixture.whenStable();
		expect(intents).toHaveLength(0);
		const report = await axe.run(root, { rules: { 'color-contrast': { enabled: false } } });
		expect(report.violations.map((item) => item.id)).toEqual([]);
		button(root, 'Apply Component').click();
		expect(intents).toHaveLength(1);
		const intent = intents[0];
		if (
			intent.kind !== 'add' ||
			intent.component.data.kind !== 'native_behavior' ||
			intent.component.data.behavior.kind !== 'state_machine'
		)
			throw new Error('Expected machine Add');
		const definition: MachineDefinition = intent.component.data.behavior.definition;
		expect(definition.initial).toBe('closed');
		expect(definition.states[0].transitions).toEqual([
			{ when: { kind: 'after_ticks', ticks: 180 }, next: 'closed' },
		]);
		button(root, 'Discard Component Draft').click();
		await fixture.whenStable();
		expect(root.querySelector('editor-machine-editor')).toBeNull();
		expect(intents).toHaveLength(1);
	});
});

describe('character-controller authoring', () => {
	it('keeps the surface limit by default and preserves zero as a flat-only restriction', () => {
		const draft = componentDraft('character_controller', 'controller', 'actor');
		expect(componentFromDraft(draft, box, [], []).data).not.toHaveProperty('settings.max_slope_degrees');
		draft.controller.max_slope_degrees = '90';
		expect(() => componentFromDraft(draft, box, [], [])).toThrow('Maximum slope');
		draft.controller.max_slope_degrees = '0';
		const record = componentFromDraft(draft, box, [], []);
		expect(validComponentViews([record])).toBe(true);
		expect(record.data).toMatchObject({settings: {max_slope_degrees: 0}});
		expect(componentDraft('character_controller', 'controller', 'actor', record).controller.max_slope_degrees).toBe('0');
	});
	it('round-trips optional crouch, validates its action and height, and removes disabled settings', () => {
		const draft = componentDraft('character_controller', 'controller', 'actor');
		draft.controller.crouch = true;
		draft.controller.crouch_action = 'jump';
		expect(() => componentFromDraft(draft, box, [], [])).toThrow('distinct from jump');
		draft.controller.crouch_action = 'duck';
		draft.controller.crouch_height = '0.1';
		expect(() => componentFromDraft(draft, box, [], [])).toThrow('step height');
		draft.controller.crouch_height = '0.75';
		const record = componentFromDraft(draft, box, [], []);
		expect(validComponentViews([record])).toBe(true);
		expect(record.data).toMatchObject({settings: {crouch: {action: 'duck', height: 0.75, speed: 2}}});
		const restored = componentDraft('character_controller', 'controller', 'actor', record);
		expect(restored.controller.crouch_action).toBe('duck');
		expect(restored.controller.crouch_height).toBe('0.75');
		restored.controller.crouch = false;
		expect(componentFromDraft(restored, box, [], []).data).not.toHaveProperty('settings.crouch');
	});
	it('validates finite tuning and integer windows, preserves disabled settings, and rejects a second singleton', () => {
		const draft = componentDraft('character_controller', 'controller', 'actor');
		draft.enabled = false;
		const record = componentFromDraft(draft, box, [], []);
		expect(record.enabled).toBe(false);
		expect(validComponentViews([record])).toBe(true);
		expect(validComponentViews([record, { ...record, id: 'controller2' }])).toBe(false);
		draft.controller.gravity = 'NaN';
		expect(() => componentFromDraft(draft, box, [], [])).toThrow('finite');
		draft.controller.gravity = '20';
		draft.controller.coyote_ticks = '1.5';
		expect(() => componentFromDraft(draft, box, [], [])).toThrow('whole number');
	});
	it('shows the root/box contract and authors named jump bindings without silently changing input', async () => {
		const fixture = TestBed.createComponent(ComponentEditor);
		fixture.componentRef.setInput('types', [types[1]]);
		fixture.componentRef.setInput('editable', true);
		await fixture.whenStable();
		const root: HTMLElement = fixture.nativeElement;
		const intents: ComponentEditIntent[] = [];
		fixture.componentInstance.actionRequested.subscribe((event) => intents.push(event));
		button(root, 'Add Component').click();
		await fixture.whenStable();
		expect(root.textContent).toContain('Unpack and detachment');
		change(root, 'Jump action ID', 'vault');
		const enable = [...root.querySelectorAll('label')].find(label => label.textContent?.includes('Enable crouch'));
		enable!.querySelector('input')!.click();
		await fixture.whenStable();
		change(root, 'Crouch action ID', 'duck');
		change(root, 'Crouch height (m)', '0.75');
		await fixture.whenStable();
		button(root, 'Apply Component').click();
		expect(intents).toHaveLength(1);
		const intent = intents[0];
		if (intent.kind !== 'add' || intent.component.data.kind !== 'character_controller')
			throw new Error('Expected controller Add');
		expect(intent.component.data.settings.jump_action).toBe('vault');
		expect(intent.component.data.settings.crouch).toEqual({action: 'duck', height: 0.75, speed: 2});
	});
});
