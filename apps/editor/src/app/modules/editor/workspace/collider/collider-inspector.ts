import {Component, computed, effect, inject, input, output, signal} from '@angular/core';
import {formatInspectorNumber} from '../../../../core/editor/authoring-number';
import type {Collider} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {PHYSICS_LAYER_COUNT} from '../../../../core/editor/physics-layers.models';
import {
    changeColliderNumber,
    COLLIDER_NUMBER_ERROR,
    type ColliderInteractionChange,
    type ColliderKind,
    colliderLayerEnabled,
    colliderNumber,
    type ColliderNumberField,
    normalizeColliderInteraction,
    parseColliderNumber,
} from './collider';

interface NumberField {
    readonly key: string;
    readonly label: string;
    readonly field: ColliderNumberField;
    readonly axis: 0 | 1 | 2;
    readonly positive: boolean;
}

let nextColliderId = 0;

@Component({
    selector: 'editor-collider-inspector',
    templateUrl: './collider-inspector.html',
    styleUrl: './collider-inspector.scss',
})
export class ColliderInspector {
    readonly collider = input<Collider | null>(null);
    readonly contextKey = input('');
    readonly bakeMeshKey = input('');
    readonly editable = input(false);
    readonly editStarted = output<void>();
    readonly colliderChanged = output<Collider>();
    readonly draftInvalid = output<void>();
    readonly shapeChanged = output<ColliderKind>();
    readonly interactionChanged = output<ColliderInteractionChange>();
    readonly editCommitted = output<void>();
    readonly editCancelled = output<void>();
    protected readonly errorId = `collider-error-${nextColliderId++}`;
    protected readonly numberError = computed(() => this.active()?.key === 'slope'
        ? 'Enter a maximum slope from 0 to 89 degrees.' : COLLIDER_NUMBER_ERROR);
    protected readonly kind = computed(() => this.collider()?.kind ?? 'none');
    protected readonly baking = signal(false);
    protected readonly bakeMessage = signal('');
    protected readonly interaction = computed(() => normalizeColliderInteraction(this.collider()?.interaction));
    private readonly editor = inject(EditorService, {optional: true});
    private readonly projectLayers = computed(() => this.editor?.snapshot?.()?.project.physics_layers?.layers ?? []);
    protected readonly namedLayers = computed(() => this.projectLayers().filter(layer => !layer.archived));
    protected readonly selectedLayer = computed(() => this.namedLayers().find(layer =>
        this.interaction().layers === 2 ** layer.bit) ?? null);
    protected readonly triggerLayer = computed(() => this.namedLayers().find(layer => layer.id === 'trigger') ?? null);
    protected readonly reviewingTrigger = signal(false);
    protected readonly collisionLayers = computed(() => {
        const labels = new Map(this.projectLayers().map(layer => [layer.bit, layer.label]));
        return Array.from({length: PHYSICS_LAYER_COUNT}, (_value, bit) => ({bit, label: bit + 1, name: labels.get(bit)}));
    });
    protected readonly filterGroups = [
        {field: 'layers', label: 'Belongs to layers', checkboxLabel: 'Belongs to layer', allLabel: 'Belong to all layers', noneLabel: 'Belong to no layers'},
        {field: 'mask', label: 'Detects layers', checkboxLabel: 'Detects layer', allLabel: 'Detect all layers', noneLabel: 'Detect no layers'},
    ] as const;
    protected readonly filterHelpId = `${this.errorId}-filter-help`;
    protected readonly fields = computed<readonly NumberField[]>(() => {
        const collider = this.collider();
        if (!collider) return [];
        const axes = [0, 1, 2] as const;
        const offset = axes.map(axis => ({
            key: `offset-${axis}`, label: `Collider Offset ${['X', 'Y', 'Z'][axis]}`,
            field: 'offset' as const, axis, positive: false,
        }));
        if (collider.kind === 'sphere') {
            return [...offset, {key: 'radius', label: 'Collider Radius', field: 'radius', axis: 0, positive: true}];
        }
        if (collider.kind === 'particle_surface') return offset;
        if (collider.kind === 'heightfield') {
            return [...offset, {key: 'slope', label: 'Maximum walkable slope (°)', field: 'max_walkable_slope_degrees', axis: 0, positive: false}];
        }
        return [...offset, ...axes.map(axis => ({
            key: `half-extents-${axis}`, label: `Collider Half extents ${['X', 'Y', 'Z'][axis]}`,
            field: 'half_extents' as const, axis, positive: true,
        }))];
    });
    protected readonly focused = signal<string | null>(null);
    protected readonly active = signal<{key: string; raw: string; invalid: boolean} | null>(null);

    constructor() {
        effect(() => {
            this.contextKey();
            this.kind();
            this.bakeMessage.set('');
            this.focused.set(null);
            this.active.set(null);
        });
        effect(() => {
            this.contextKey();
            this.kind();
            this.editable();
            this.triggerLayer();
            this.reviewingTrigger.set(false);
        });
    }

    protected display(field: NumberField): string {
        const active = this.active();
        if (active?.key === field.key) return active.raw;
        const precise = this.preciseValue(field);
        return precise === null ? '' : formatInspectorNumber(precise);
    }

    protected preciseValue(field: NumberField): number | null {
        const collider = this.collider();
        return collider ? colliderNumber(collider, field.field, field.axis) : null;
    }

    protected changeShape(select: HTMLSelectElement): void {
        const kind = select.value;
        select.value = this.kind();
        if (this.editable() && (kind === 'none' || kind === 'box' || kind === 'sphere')) this.shapeChanged.emit(kind);
    }

    protected async bake(): Promise<void> {
        const key = this.bakeMeshKey();
        if (!key || !this.editor || this.baking() || !this.editable()) return;
        const context = this.contextKey();
        this.baking.set(true);
        this.bakeMessage.set('');
        try {
            const terrain = await this.editor.bakeTerrainCollider(key);
            if (key !== this.bakeMeshKey() || context !== this.contextKey() || !this.editable()) return;
            const current = this.collider();
            const filters = normalizeColliderInteraction(current?.interaction);
            this.colliderChanged.emit({...terrain, interaction: {...filters, sensor: false},
                max_walkable_slope_degrees: current?.kind === 'heightfield' ? current.max_walkable_slope_degrees : terrain.max_walkable_slope_degrees});
            this.bakeMessage.set(`Baked ${terrain.columns} × ${terrain.rows} height samples.`);
        } catch (error) {
            if (key === this.bakeMeshKey() && context === this.contextKey()) this.bakeMessage.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.baking.set(false);
        }
    }

    protected changeMode(select: HTMLSelectElement): void {
        const mode = select.value;
        select.value = this.interaction().sensor ? 'sensor' : 'blocking';
        if (this.editable() && this.collider() && (mode === 'blocking' || mode === 'sensor')) {
            this.interactionChanged.emit({kind: 'sensor', sensor: mode === 'sensor'});
        }
    }

    protected chooseLayer(select: HTMLSelectElement): void {
        const selected = this.namedLayers().find(layer => select.value === String(layer.bit));
        const current = this.selectedLayer();
        select.value = current === null ? '' : String(current.bit);
        if (selected && selected !== current) this.changeFilter('layers', 2 ** selected.bit);
    }

    protected useTriggerPreset(): void {
        const layer = this.triggerLayer();
        if (!layer || !this.editable() || !this.collider() || !this.reviewingTrigger()) return;
        this.reviewingTrigger.set(false);
        this.interactionChanged.emit({kind: 'preset', layers: 2 ** layer.bit, sensor: true});
    }

    protected layerEnabled(field: 'layers' | 'mask', bit: number): boolean {
        return colliderLayerEnabled(this.interaction()[field], bit);
    }

    protected changeLayer(field: 'layers' | 'mask', bit: number, input: HTMLInputElement): void {
        const enabled = input.checked;
        input.checked = this.layerEnabled(field, bit);
        if (this.editable() && this.collider()) this.interactionChanged.emit({kind: 'layer', field, bit, enabled});
    }

    protected changeFilter(field: 'layers' | 'mask', value: number): void {
        if (this.editable() && this.collider()) this.interactionChanged.emit({kind: 'filter', field, value});
    }

    protected start(field: NumberField, input: HTMLInputElement): void {
        if (!this.editable() || this.active()?.key === field.key) return;
        this.active.set({key: field.key, raw: input.value, invalid: false});
        this.editStarted.emit();
    }

    protected focus(field: NumberField, input: HTMLInputElement): void {
        this.focused.set(field.key);
        this.start(field, input);
    }

    protected blur(field: NumberField, input: HTMLInputElement): void {
        if (this.focused() === field.key) this.focused.set(null);
        this.finish(field, input);
    }

    protected change(field: NumberField, input: HTMLInputElement): void {
        if (!this.editable()) return;
        this.start(field, input);
        let value = parseColliderNumber(input.value, field.positive);
        if (field.field === 'max_walkable_slope_degrees' && value !== null && (value < 0 || value > 89)) value = null;
        this.active.set({key: field.key, raw: input.value, invalid: value === null});
        if (value === null) {
            this.draftInvalid.emit();
            return;
        }
        const collider = this.collider();
        if (collider) this.colliderChanged.emit(changeColliderNumber(collider, field.field, field.axis, value));
    }

    protected finish(field: NumberField, input: HTMLInputElement, cancel = false): void {
        const active = this.active();
        if (active?.key !== field.key) return;
        this.active.set(null);
        input.value = this.display(field);
        if (cancel || active.invalid) this.editCancelled.emit();
        else this.editCommitted.emit();
    }

    protected keydown(event: KeyboardEvent, field: NumberField, input: HTMLInputElement): void {
        if (event.key !== 'Enter' && event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        this.finish(field, input, event.key === 'Escape');
    }
}
