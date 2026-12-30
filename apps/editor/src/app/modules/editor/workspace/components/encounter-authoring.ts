import {Component, computed, inject, input, output, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {EMPTY_PHYSICS_LAYERS, type PhysicsLayers} from '../../../../core/editor/physics-layers.models';
import {machineError, type MachineAction, type MachineDefinition, type MachineState} from '../../../../core/editor/state-machine.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {normalizeColliderInteraction} from '../collider/collider';
import {enabledCollider, perceptionMask} from '../collider/perception-zone';
import {sceneReferenceOptions} from '../scene-reference-options';
import type {ComponentTarget} from './component-draft';
import {EncounterPresets, type EncounterParameters} from './encounter-presets';

export function detectsActor(sensor: ComponentTarget, actor: ComponentTarget, policy: PhysicsLayers): boolean {
    const volume = enabledCollider(sensor), body = enabledCollider(actor);
    if (sensor.key === actor.key || !volume?.interaction?.sensor || !body || body.interaction?.sensor) return false;
    const {layers, mask} = normalizeColliderInteraction(volume.interaction);
    for (let bit = 0; bit < 32; bit++) {
        if ((layers & (1 << bit)) && (perceptionMask(bit, actor, policy) & mask)) return true;
    }
    return false;
}

function targetAllowed(item: ComponentTarget, gate: boolean): boolean {
    const components = item.component_views ?? item.components;
    const mesh = components?.some(record => record.data.kind === 'mesh_renderer') ||
        (!!item.model_path && item.model_path !== '__no_mesh__');
    if (!mesh || item.active === false) return false;
    if (!gate) return true;
    const collider = enabledCollider(item);
    return !!collider && !collider.interaction?.sensor && !item.character_controller && !item.player_controller &&
        !item.boundRigidBody && !item.terrain_tile && !item.water_surface;
}

export function encounterTable(sensor: string, actor: string, target: string, settings: EncounterParameters): MachineDefinition | string {
    const {response, action, delay, duration} = settings;
    if (!['open', 'close', 'show', 'hide'].includes(response)) return 'Choose a response.';
    if (![delay, duration].every(value => /^\d+$/.test(value) && Number(value) <= 1_000_000)) {
        return 'Use whole tick counts from 0 to 1000000.';
    }
    const gate = response === 'open' || response === 'close';
    const actions = (active: boolean): MachineAction[] => {
        const visible = active === (response === 'show' || response === 'close');
        const result: MachineAction[] = [{kind: 'set_visible', entity: target, visible}];
        if (gate) result.push({kind: 'set_collision_enabled', entity: target, enabled: visible});
        return result;
    };
    const states: MachineState[] = [{
        id: 'armed', on_enter: actions(false), transitions: [{
            when: {kind: 'signal', source: null, signal: 'activated'}, next: Number(delay) ? 'waiting' : 'active',
        }],
    }];
    if (Number(delay)) states.push({id: 'waiting', on_enter: [],
        transitions: [{when: {kind: 'after_ticks', ticks: Number(delay)}, next: 'active'}]});
    states.push({id: 'active', on_enter: actions(true), transitions: Number(duration) ?
        [{when: {kind: 'after_ticks', ticks: Number(duration)}, next: 'armed'}] : []});
    const machine: MachineDefinition = {schema_version: 1, initial: 'armed', states,
        inputs: [{id: 'encounter', sensor, actor, signal: 'activated', ...(action ? {action} : {})}]};
    return machineError(machine) ?? machine;
}

@Component({
    selector: 'editor-encounter-authoring',
    imports: [EditorSearchPicker, FormField, EncounterPresets],
    templateUrl: './encounter-authoring.html',
    styleUrl: './machine-editor.scss',
})
export class EncounterAuthoring {
    readonly entities = input.required<readonly ComponentTarget[]>();
    readonly disabled = input(false);
    readonly gameActions = input.required<readonly string[]>();
    readonly changed = output<MachineDefinition>();
    private readonly editor = inject(EditorService, {optional: true});
    protected readonly open = signal(false);
    protected readonly sensor = signal('');
    protected readonly actor = signal('');
    protected readonly target = signal('');
    protected readonly values = signal<EncounterParameters>({response: 'open', action: '', delay: '0', duration: '0'});
    protected readonly fields = form(this.values);
    protected readonly sensors = computed(() => sceneReferenceOptions(this.entities().filter(item =>
        enabledCollider(item)?.interaction?.sensor)));
    protected readonly actors = computed(() => {
        const sensor = this.entities().find(item => item.key === this.sensor());
        if (!sensor) return [];
        const policy = this.editor?.snapshot?.()?.project?.physics_layers ?? EMPTY_PHYSICS_LAYERS;
        return sceneReferenceOptions(this.entities().filter(item => detectsActor(sensor, item, policy)));
    });
    protected readonly gate = computed(() => ['open', 'close'].includes(this.values().response));
    protected readonly targets = computed(() => sceneReferenceOptions(this.entities().filter(item =>
        item.key !== this.sensor() && item.key !== this.actor() && targetAllowed(item, this.gate()))));
    protected readonly preview = computed(() => {
        const actor = this.entities().find(item => item.key === this.actor());
        const {action} = this.values();
        if (!this.sensors().some(item => item.id === this.sensor())) return 'Choose an enabled sensor collider.';
        if (!actor || !this.actors().some(item => item.id === actor.key)) return 'Choose a solid actor allowed by both masks and the physics matrix.';
        if (action && (!actor.player_controller?.enabled || !actor.player_controller.settings.local ||
            !this.gameActions().includes(action))) return 'Choose an available action and the enabled local player.';
        if (!this.targets().some(item => item.id === this.target())) return this.gate() ?
            'Choose a separate mesh with a solid collider and no controller or rigid body.' : 'Choose another mesh.';
        return encounterTable(this.sensor(), actor.key, this.target(), this.values());
    });
    protected readonly problem = computed(() => {
        const result = this.preview();
        return typeof result === 'string' ? result : '';
    });
    protected stage(): void {
        const next = this.preview();
        if (this.disabled() || typeof next === 'string') return;
        this.changed.emit(next);
        this.open.set(false);
    }
}
