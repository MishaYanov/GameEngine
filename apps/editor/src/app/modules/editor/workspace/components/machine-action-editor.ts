import {Component, computed, input, output, signal} from '@angular/core';
import {
	GAMEPLAY_SIGNALS,
	MACHINE_DESCRIPTOR,
	type GameplaySignal,
	type MachineAction,
} from '../../../../core/editor/state-machine.models';
import {isMaterialTarget, machineLightTarget, type ComponentTarget} from './component-draft';
import {surfaceHeightTargets} from './surface-height-targets';
import {parseF32} from '../../../../core/editor/authoring-number';
import {MATERIAL_FLOATS, materialFloat} from '../../../../core/editor/material-float.models';
import {DecimalInput} from '../../../../shared/decimal-input';
import { MachineReferencePicker } from './machine-reference-picker';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {sceneReferenceOptions} from '../scene-reference-options';
import {EnvironmentSpeedField} from '../environment-profiles/environment-speed-field';

@Component({
	selector: 'editor-machine-action',
    imports: [DecimalInput, MachineReferencePicker, EditorSearchPicker, EnvironmentSpeedField],
	template: `
		<label
			>Entry action<select #kind [value]="value().kind" (change)="choose(kind.value)">
				<option value="emit">Send signal</option>
				<option value="set_visible">Set visibility</option>
				<option value="set_light">Set light</option>
				<option value="set_collision_enabled">Set collision</option>
				<option value="set_material_float">Set material parameter</option>
				<option value="set_surface_height">Set surface height</option>
				<option value="set_environment_scale">Set environment speed</option>
				<option value="despawn_owner">Despawn owner</option>
			</select></label
		>
		@let action = value();
		@if (action.kind === 'emit') {
			<editor-machine-reference
				label="Recipient"
				[entities]="entities()"
				[value]="action.target"
				[disabled]="disabled()"
				[referenceField]="referencePrefix() ? referencePrefix() + ': Signal target' : null"
				(changed)="changed.emit({ kind: 'emit', target: $event, signal: action.signal })"
			/>
			<label
				>Signal<select #signal [value]="action.signal" (change)="setSignal(signal.value)">
					@for (item of signals; track item) {
						<option [value]="item" [selected]="item === action.signal">{{ item }}</option>
					}
				</select></label
			>
		} @else if (action.kind === 'set_environment_scale') {
			<editor-environment-speed [scaleMilli]="action.scale_milli"
				(scaleMilliChanged)="changed.emit({kind: 'set_environment_scale', scale_milli: $event})"/>
		} @else if (action.kind !== 'despawn_owner') {
			<editor-search-picker label="Target entity" placeholder="Search entities…"
				[attr.data-component-reference-field]="referencePrefix() ? referencePrefix() + ': Target entity' : null"
				[options]="entityOptions()" [value]="action.entity" [clearable]="true"
				[disabled]="disabled()" (picked)="setEntity($event)" />
			@if (action.kind === 'set_visible') {
				<label class="check"
					><input
						#visible
						type="checkbox"
						[checked]="action.visible"
						(change)="
							changed.emit({ kind: 'set_visible', entity: action.entity, visible: visible.checked })
						"
					/>Visible</label
				>
			} @else if (action.kind === 'set_light') {
				<label class="check"><input #lightEnabled type="checkbox" [checked]="action.enabled"
					(change)="setLightEnabled(lightEnabled.checked)"/>Light enabled</label>
				<label>Light intensity
					<input #intensity type="number" min="0" max="1000000" step="any" inputmode="decimal"
						[value]="action.intensity" (input)="setLightIntensity(intensity.valueAsNumber)"/>
				</label>
				@for (channel of lightChannels; track channel; let i = $index) {
					<label>Linear {{ channel }}
						<input #color type="number" min="0" max="1" step="any" inputmode="decimal"
							[value]="action.color[i]" (input)="setLightChannel(i, color.valueAsNumber)"/>
					</label>
				}
				<p>Use a light on an active object. Enter linear RGB values from 0 to 1.</p>
			} @else if (action.kind === 'set_surface_height') {
				<label>Surface height (world units)
					<input #height type="number" min="0.001" max="10000" step="any" inputmode="decimal"
						[value]="action.height" (input)="setHeight(height.valueAsNumber)"/>
				</label>
				<p>Set the total height from 0.001 to 10000. The mesh and box collider resize together from the base.</p>
				<p>Use an active, unrotated root mesh with positive scale, a solid box and no controller or rigid body.</p>
			} @else if (action.kind === 'set_material_float') {
				<label>Material parameter
					<select #channel [value]="action.parameter" (change)="setParameter(channel.value)">
						@for (item of materialFloats; track item.name) {
							<option [value]="item.name" [selected]="item.name === action.parameter">{{ item.label }}</option>
						}
					</select>
				</label>
				@if (parameter(); as selected) {
					<!-- A pending decimal draft belongs to just one parameter, even before blur. -->
					@for (target of [selected]; track target.name) {
						<label>Target {{ target.label.toLowerCase() }}
							<input type="number" min="0" [attr.max]="target.max" step="any" inputmode="decimal"
								[editorDecimal]="action.value" (decimalInput)="setMaterialValue($event)"/>
						</label>
					}
					<p>Range 0–{{ selected.max }}. Default {{ selected.neutral }}.</p>
					@if (selected.name === 'displacement') {
						<p>Vertical movement in world units. The collider stays in place.</p>
					}
				}
				@if (fixedHz(); as hz) {
					<label>Duration (seconds)
						<input #seconds inputmode="decimal" [editorDecimal]="secondsDraft() ?? action.duration_ticks / hz"
							(input)="setDuration(seconds.value, hz)" (blur)="secondsDraft.set(null)"/>
					</label>
					@if (action.duration_ticks === 0) {
						<p>Applies immediately.</p>
					} @else if (action.duration_ticks > 0) {
						<p>{{ action.duration_ticks }} simulation ticks at {{ hz }} Hz.</p>
					}
				} @else {
					<p>Open a project to edit the duration in seconds.</p>
				}
			} @else {
				<label class="check"
					><input
						#enabled
						type="checkbox"
						[checked]="action.enabled"
						(change)="
							changed.emit({
								kind: 'set_collision_enabled',
								entity: action.entity,
								enabled: enabled.checked,
							})
						"
					/>Collision enabled</label
				>
			}
		} @else {
			<p>Retires the spawned owner and its owned children. Authored owners cannot be despawned.</p>
		}
	`,
	styleUrl: './machine-editor.scss',
})
export class MachineActionEditor {
	readonly value = input.required<MachineAction>();
	readonly entities = input<readonly ComponentTarget[]>([]);
	readonly fixedHz = input.required<number | null>();
    readonly disabled = input(false);
    readonly referencePrefix = input<string>();
	readonly changed = output<MachineAction>();
	protected readonly materialFloats = MATERIAL_FLOATS;
	protected readonly lightChannels = ['red', 'green', 'blue'] as const;
	protected readonly parameter = computed(() => {
		const action = this.value();
		return action.kind === 'set_material_float' ? materialFloat(action.parameter) : undefined;
	});
	protected readonly entityOptions = computed(() => {
		const entities = this.entities();
		switch (this.value().kind) {
			case 'set_material_float': return sceneReferenceOptions(entities.filter(isMaterialTarget));
			case 'set_surface_height': return sceneReferenceOptions(surfaceHeightTargets(entities));
			case 'set_light': return sceneReferenceOptions(entities.filter(machineLightTarget));
			default: return sceneReferenceOptions(entities);
		}
	});
	protected readonly secondsDraft = signal<string | null>(null);
	protected readonly signals = GAMEPLAY_SIGNALS;
	protected choose(kind: string): void {
		switch (kind) {
			case 'emit':
				this.changed.emit({ kind, target: { entity: '', component: '' }, signal: 'activated' });
				break;
			case 'set_visible':
				this.changed.emit({ kind, entity: '', visible: true });
				break;
			case 'set_collision_enabled':
				this.changed.emit({ kind, entity: '', enabled: true });
				break;
			case 'set_material_float':
				this.changed.emit({kind, entity: '', parameter: 'saturation', value: 1, duration_ticks: 0});
				break;
			case 'set_environment_scale':
				this.changed.emit({kind, scale_milli: 1000});
				break;
			case 'set_surface_height':
				this.changed.emit({kind, entity: '', height: 1});
				break;
			case 'set_light':
				this.changed.emit({kind, entity: '', enabled: true, intensity: 1, color: [1, 1, 1]});
				break;
			case 'despawn_owner':
				this.changed.emit({ kind });
				break;
		}
	}
	protected setSignal(value: string): void {
		const action = this.value();
		if (action.kind === 'emit' && this.signals.some((item) => item === value))
			this.changed.emit({ ...action, signal: value as GameplaySignal });
	}
	protected setEntity(entity: string): void {
		const action = this.value();
		if (action.kind === 'set_light' && !action.entity && entity) {
			const target = this.entities().find(item => item.key === entity);
			const settings = target && machineLightTarget(target);
			if (settings) this.changed.emit({...action, entity, intensity: settings.intensity, color: settings.color});
			return;
		}
		if ('entity' in action) this.changed.emit({ ...action, entity });
	}
	protected setLightEnabled(enabled: boolean): void {
		const action = this.value();
		if (action.kind === 'set_light') this.changed.emit({...action, enabled});
	}
	protected setLightIntensity(intensity: number): void {
		const action = this.value();
		if (action.kind === 'set_light') this.changed.emit({...action, intensity});
	}
	protected setLightChannel(index: number, value: number): void {
		const action = this.value();
		if (action.kind !== 'set_light' || index < 0 || index >= 3) return;
		const color: [number, number, number] = [...action.color];
		color[index] = value;
		this.changed.emit({...action, color});
	}
	protected setHeight(height: number): void {
		const action = this.value();
		if (action.kind === 'set_surface_height') this.changed.emit({...action, height});
	}
	protected setParameter(name: string): void {
		const action = this.value();
		const channel = materialFloat(name);
		if (action.kind === 'set_material_float' && channel && channel.name !== action.parameter)
			this.changed.emit({...action, parameter: channel.name, value: channel.neutral});
	}
	protected setMaterialValue(value: number): void {
		const action = this.value();
		if (action.kind === 'set_material_float') this.changed.emit({...action, value});
	}
	protected setDuration(text: string, hz: number): void {
		const action = this.value();
		if (action.kind !== 'set_material_float') return;
		this.secondsDraft.set(text);
		const seconds = parseF32(text);
		const ticks = seconds === null || seconds < 0 || seconds > MACHINE_DESCRIPTOR.max_timer_ticks / hz
			? NaN : seconds === 0 ? 0 : Math.max(1, Math.round(seconds * hz));
		this.changed.emit({...action, duration_ticks: ticks});
	}
}
