import {Component, computed, input, linkedSignal, output} from '@angular/core';
import type {Collider} from '../../../../core/editor/editor.models';
import {PHYSICS_LAYER_COUNT, type PhysicsLayers} from '../../../../core/editor/physics-layers.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import type {ComponentTarget} from '../components/component-draft';
import {colliderLayerEnabled, normalizeColliderInteraction, parseColliderNumber} from './collider';

export function enabledCollider(target: ComponentTarget) {
    if (target.active === false || target.collision_enabled === false) return null;
    const record = (target.component_views ?? target.components)?.find(entry => entry.data.kind === 'collider');
    if (record && !record.enabled) return null;
    const collider = target.collider ?? (record?.data.kind === 'collider' ? record.data.collider : null);
    if (!collider || collider.kind === 'particle_surface') return null;
    return collider;
}

function body(target: ComponentTarget) {
    const collider = enabledCollider(target);
    return collider && normalizeColliderInteraction(collider.interaction);
}

/** Keep only reciprocal pairs allowed by the same matrix as InteractionMatrix::allows_pair. */
export function perceptionMask(sensorBit: number, target: ComponentTarget, policy: PhysicsLayers): number {
    const filters = body(target);
    if (!filters || !colliderLayerEnabled(filters.mask, sensorBit)) return 0;
    let mask = filters.layers;
    for (const [a, b] of policy.ignored_pairs) {
        if (a === sensorBit || b === sensorBit) mask = (mask & ~(1 << (a === sensorBit ? b : a))) >>> 0;
    }
    return mask;
}

@Component({
    selector: 'editor-perception-zone',
    imports: [EditorSearchPicker],
    templateUrl: './perception-zone.html',
    styleUrl: './perception-zone.scss',
})
export class PerceptionZone {
    readonly owner = input.required<string>();
    readonly collider = input.required<Collider | null>();
    readonly entities = input.required<readonly ComponentTarget[]>();
    readonly policy = input.required<PhysicsLayers>();
    readonly applied = output<Collider>();
    readonly cancelled = output<void>();
    protected readonly radius = linkedSignal(() => {
        const current = this.collider();
        return current?.kind === 'sphere' && current.interaction?.sensor ? String(current.radius) : '5';
    });
    protected readonly distance = computed(() => parseColliderNumber(this.radius(), true));
    protected readonly candidates = computed(() => this.entities()
        .filter(entity => entity.key !== this.owner() && body(entity)));
    protected readonly options = computed(() => this.candidates().map(entity => ({
        id: entity.key, label: entity.name, description: entity.key,
    })));
    protected readonly selected = linkedSignal(() =>
        this.candidates().find(entity => entity.player_controller?.enabled)?.key ?? this.candidates()[0]?.key ?? '');
    protected readonly target = computed(() => this.candidates().find(item => item.key === this.selected()));
    protected readonly layers = computed(() => {
        const named = new Map(this.policy().layers.map(layer => [layer.bit, layer]));
        return Array.from({length: PHYSICS_LAYER_COUNT}, (_, bit) => ({
            bit, label: named.get(bit)?.label ?? 'Layer ' + (bit + 1),
        })).filter(layer => !named.get(layer.bit)?.archived);
    });
    protected readonly templates = computed(() => {
        const bits = new Set(this.layers().map(layer => layer.bit));
        return this.candidates().flatMap(target => {
            const collider = enabledCollider(target);
            if (collider?.kind !== 'sphere' || !collider.interaction?.sensor) return [];
            const bit = Math.log2(normalizeColliderInteraction(collider.interaction).layers);
            if (!bits.has(bit)) return [];
            return [{id: target.key, label: target.name, description: target.key + ' · ' + collider.radius + ' m',
                radius: collider.radius, bit}];
        });
    });
    protected readonly sensorBit = linkedSignal(() =>
        this.policy().layers.find(layer => !layer.archived && layer.id === 'trigger')?.bit
            ?? this.layers()[0]?.bit ?? -1);
    protected readonly zone = computed<Collider | null>(() => {
        const target = this.target();
        const bit = this.sensorBit();
        const radius = this.distance();
        if (!target || !this.layers().some(layer => layer.bit === bit) || radius === null) return null;
        const mask = perceptionMask(bit, target, this.policy());
        if (!mask) return null;
        return {kind: 'sphere', radius, offset: this.collider()?.offset ?? [0, 0, 0],
            interaction: {sensor: true, layers: 2 ** bit, mask}};
    });
    protected readonly matches = computed(() => {
        const mask = this.zone()?.interaction?.mask;
        if (!mask) return [];
        return this.candidates().filter(entity => {
            const filters = body(entity);
            return filters && colliderLayerEnabled(filters.mask, this.sensorBit()) && (filters.layers & mask) !== 0;
        });
    });
    protected readonly condition = computed(() =>
        'game.entered(' + JSON.stringify(this.owner()) + ', ' + JSON.stringify(this.selected()) + ')');

    protected reuse(key: string): void {
        const template = this.templates().find(item => item.id === key);
        if (!template) return;
        this.radius.set(String(template.radius));
        this.sensorBit.set(template.bit);
    }

    protected apply(): void {
        const zone = this.zone();
        if (zone) this.applied.emit(zone);
    }
}
