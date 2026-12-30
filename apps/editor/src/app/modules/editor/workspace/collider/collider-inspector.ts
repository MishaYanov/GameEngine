import {Component, computed, effect, inject, input, output, signal} from '@angular/core';
import {formatDecimalInput, roundDecimalInput} from '../../../../core/editor/authoring-number';
import {MAX_COLLIDER_PARTS} from '../../../../core/editor/editor-components';
import type {Collider, ColliderPart, CompoundCollider, MeshCollider} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {EMPTY_PHYSICS_LAYERS, PHYSICS_LAYER_COUNT} from '../../../../core/editor/physics-layers.models';
import type {ComponentTarget} from '../components/component-draft';
import {PerceptionZone} from './perception-zone';
import {
    changeColliderNumber,
    changePartNumber,
    COLLIDER_NUMBER_ERROR,
    type ColliderInteractionChange,
    type ColliderKind,
    type ColliderPartField,
    colliderLayerEnabled,
    colliderNumber,
    type ColliderNumberField,
    defaultColliderPart,
    normalizeColliderInteraction,
    parseColliderNumber,
    partNumber,
} from './collider';

type NumberField = {
    readonly key: string;
    readonly label: string;
    readonly axis: 0 | 1 | 2;
    readonly positive: boolean;
} & ({readonly field: ColliderNumberField; readonly partIndex?: never} |
    {readonly field: ColliderPartField; readonly partIndex: number});

const AXES = [0, 1, 2] as const;
const LABELS = ['X', 'Y', 'Z'];

function partFields(part: ColliderPart, partIndex: number): NumberField[] {
    const field = (name: ColliderPartField, axis: 0 | 1 | 2, label: string, positive: boolean): NumberField =>
        ({key: `part-${partIndex}-${name}-${axis}`, partIndex, field: name, axis, label, positive});
    const offsets = AXES.map(axis => field('offset', axis, `Part offset ${LABELS[axis]}`, false));
    if (part.kind === 'sphere') return [...offsets, field('radius', 0, 'Part radius', true)];
    return [...offsets,
        ...AXES.map(axis => field('half_extents', axis, `Part half extents ${LABELS[axis]}`, true)),
        ...AXES.map(axis => field('rotation', axis, `Part rotation ${LABELS[axis]} (°)`, false)),
    ];
}

let nextColliderId = 0;

@Component({
    selector: 'editor-collider-inspector',
    imports: [PerceptionZone],
    templateUrl: './collider-inspector.html',
    styleUrl: './collider-inspector.scss',
})
export class ColliderInspector {
    readonly collider = input<Collider | null>(null);
    readonly contextKey = input('');
    readonly ownerKey = input('');
    readonly targets = input<readonly ComponentTarget[]>([]);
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
    protected readonly layerPolicy = computed(() => this.editor?.snapshot?.()?.project.physics_layers ?? EMPTY_PHYSICS_LAYERS);
    private readonly projectLayers = computed(() => this.layerPolicy().layers);
    protected readonly reviewingZone = signal(false);
    protected readonly canCreateZone = computed(() => {
        if (!this.editable() || !this.ownerKey() || !['box', 'sphere', 'oriented_box', 'none'].includes(this.kind())) return false;
        const owner = this.targets().find(entity => entity.key === this.ownerKey());
        return !!owner && !owner.character_controller && !owner.player_controller && !owner.boundRigidBody;
    });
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
    protected readonly maxParts = MAX_COLLIDER_PARTS;
    protected readonly compound = computed(() => {
        const collider = this.collider();
        return collider?.kind === 'compound' ? collider : null;
    });
    private readonly requestedPart = signal(0);
    protected readonly partIndex = computed(() => Math.min(this.requestedPart(), (this.compound()?.parts.length ?? 1) - 1));
    protected readonly fields = computed<readonly NumberField[]>(() => {
        const collider = this.collider();
        if (!collider) return [];
        const offset = AXES.map(axis => ({
            key: `offset-${axis}`, label: `Collider Offset ${LABELS[axis]}`,
            field: 'offset' as const, axis, positive: false,
        }));
        if (collider.kind === 'sphere') {
            return [...offset, {key: 'radius', label: 'Collider Radius', field: 'radius', axis: 0, positive: true}];
        }
        if (collider.kind === 'particle_surface' || collider.kind === 'convex_hull' || collider.kind === 'static_tri_mesh') return offset;
        if (collider.kind === 'compound') {
            const index = this.partIndex();
            const part = collider.parts[index];
            return part ? [...offset, ...partFields(part, index)] : offset;
        }
        if (collider.kind === 'heightfield') {
            return [...offset, {key: 'slope', label: 'Maximum walkable slope (°)', field: 'max_walkable_slope_degrees', axis: 0, positive: false}];
        }
        return [...offset, ...AXES.map(axis => ({
            key: `half-extents-${axis}`, label: `Collider Half extents ${LABELS[axis]}`,
            field: 'half_extents' as const, axis, positive: true,
        }))];
    });
    protected readonly focused = signal<string | null>(null);
    protected readonly active = signal<{key: string; raw: string; invalid: boolean} | null>(null);

    constructor() {
        effect(() => {
            this.contextKey();
            this.kind();
            this.requestedPart.set(0);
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
            this.ownerKey();
            this.reviewingZone.set(false);
        });
    }

    protected display(field: NumberField): string {
        const active = this.active();
        if (active?.key === field.key) return active.raw;
        const precise = this.preciseValue(field);
        return precise === null ? '' : formatDecimalInput(precise);
    }

    protected preciseValue(field: NumberField): number | null {
        const collider = this.collider();
        if (field.partIndex !== undefined) {
            const part = this.compound()?.parts[field.partIndex];
            if (!part) return null;
            const value = partNumber(part, field.field, field.axis);
            return field.field === 'rotation' ? value * 180 / Math.PI : value;
        }
        return collider ? colliderNumber(collider, field.field, field.axis) : null;
    }

    protected changeShape(select: HTMLSelectElement): void {
        const kind = select.value;
        select.value = this.kind();
        if (this.editable() && (kind === 'none' || kind === 'box' || kind === 'oriented_box' || kind === 'sphere' || kind === 'compound')) {
            this.shapeChanged.emit(kind);
        }
    }

    protected selectPart(select: HTMLSelectElement): void {
        this.requestedPart.set(select.selectedIndex);
    }

    protected addPart(kind: ColliderPart['kind']): void {
        const compound = this.compound();
        if (!this.editable() || !compound || compound.parts.length >= MAX_COLLIDER_PARTS) return;
        this.commitPartList(compound, [...compound.parts, defaultColliderPart(kind)]);
        this.requestedPart.set(compound.parts.length);
    }

    protected removePart(): void {
        const compound = this.compound();
        if (!this.editable() || !compound || compound.parts.length <= 1) return;
        const index = this.partIndex();
        this.commitPartList(compound, compound.parts.filter((_, part) => part !== index));
        this.requestedPart.set(Math.min(index, compound.parts.length - 2));
    }

    private commitPartList(compound: CompoundCollider, parts: readonly ColliderPart[]): void {
        this.editStarted.emit();
        this.colliderChanged.emit({...compound, parts});
        this.editCommitted.emit();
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

    protected async bakeMesh(kind: MeshCollider['kind']): Promise<void> {
        const key = this.bakeMeshKey();
        if (!key || !this.editor || this.baking() || !this.editable()) return;
        const context = this.contextKey();
        this.baking.set(true);
        this.bakeMessage.set('');
        try {
            const collider = await this.editor.bakeMeshCollider(key, kind);
            if (key !== this.bakeMeshKey() || context !== this.contextKey() || !this.editable()) return;
            const current = this.collider();
            const filters = normalizeColliderInteraction(current?.interaction);
            const offset = current?.kind === kind ? current.offset : collider.offset;
            this.editStarted.emit();
            this.colliderChanged.emit({...collider, offset, interaction: {...filters, sensor: kind === 'convex_hull' && filters.sensor}});
            this.editCommitted.emit();
            this.bakeMessage.set(collider.kind === 'convex_hull' ? `Baked a hull with ${collider.vertices.length} vertices.`
                : `Baked ${collider.indices.length / 3} collision triangles.`);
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

    protected applyZone(collider: Collider): void {
        if (!this.canCreateZone() || !this.reviewingZone()) return;
        this.reviewingZone.set(false);
        this.editStarted.emit();
        this.colliderChanged.emit(collider);
        this.editCommitted.emit();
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
        value = roundDecimalInput(value);
        const collider = this.collider();
        if (field.partIndex !== undefined) {
            if (collider?.kind !== 'compound') return;
            const part = collider.parts[field.partIndex];
            if (!part) return;
            const parts = [...collider.parts];
            parts[field.partIndex] = changePartNumber(part, field.field, field.axis,
                field.field === 'rotation' ? value * Math.PI / 180 : value);
            this.colliderChanged.emit({...collider, parts});
        } else if (collider) {
            this.colliderChanged.emit(changeColliderNumber(collider, field.field, field.axis, value));
        }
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
