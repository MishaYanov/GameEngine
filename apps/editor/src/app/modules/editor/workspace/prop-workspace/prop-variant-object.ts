import {Component, computed, input, linkedSignal, output} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {Transform, Vec3} from '../../../../core/editor/editor.models';
import type {
    LinkedPrefabValue, PrefabVariantOverride, PrefabVariantPropertyKind, PropDraftEdit,
} from '../../../../core/editor/linked-prefabs.models';
import {type Vector3Change, Vector3Field} from '../../../../shared/components/vector3-field/vector3-field';
import type {PropWorkspaceObject} from './prop-workspace.service';

const vectors = [
    {key: 'position', kind: 'transform_position', label: 'Position', unit: ''},
    {key: 'rotation', kind: 'transform_rotation', label: 'Rotation', unit: 'degrees'},
    {key: 'scale', kind: 'transform_scale', label: 'Scale', unit: ''},
] as const;
type VectorField = (typeof vectors)[number];

@Component({
    selector: 'editor-prop-variant-object',
    imports: [FormField, Vector3Field],
    template: `
        <fieldset [disabled]="disabled()">
            <legend>{{ local() ? 'Local object properties' : 'Variant overrides' }}</legend>
            <div class="property">
                <label>Prop object name
                    <input [formField]="nameFields.name" (change)="commitName()"/>
                </label>
                <small>{{ local() ? 'Local' : (overridden().has('name') ? 'Overridden' : 'Inherited') }}</small>
                @if (overridden().has('name')) {
                    <button type="button" (click)="revert('name')">Revert Name</button>
                }
            </div>
            @for (field of vectorFields; track field.key) {
                <div class="property">
                    <editor-vector3-field [label]="'Prop local ' + field.key" [unit]="field.unit"
                                          [value]="displayTransform()[field.key]" [disabled]="disabled()"
                                          (valueChanged)="change(field.key, $event)" (editCommitted)="commit(field)"
                                          (editCancelled)="cancel()"/>
                    <small>{{ local() ? 'Local' : (overridden().has(field.kind) ? 'Overridden' : 'Inherited') }}</small>
                    @if (overridden().has(field.kind)) {
                        <button type="button" (click)="revert(field.kind)">Revert {{ field.label }}</button>
                    }
                </div>
            }
            @if (error(); as message) { <p role="alert">{{ message }}</p> }
        </fieldset>
    `,
    styles: `
        fieldset {display: grid; gap: var(--space-2); min-inline-size: 0; margin: 0; padding: var(--space-2)}
        .property {display: flex; flex-wrap: wrap; gap: var(--space-2); align-items: center}
        label, editor-vector3-field {display: grid; flex: 1 1 10rem; min-inline-size: 0; gap: var(--space-1)}
        p {margin: 0; color: var(--color-danger)}
    `,
})
export class PropVariantObject {
    readonly object = input.required<PropWorkspaceObject>();
    readonly overrides = input.required<readonly PrefabVariantOverride[]>();
    readonly disabled = input(false);
    readonly local = input(false);
    readonly edited = output<PropDraftEdit>();

    private readonly name = linkedSignal(() => ({name: this.object().name}));
    private readonly transform = linkedSignal(() => this.object().transform);
    protected readonly nameFields = form(this.name);
    protected readonly error = linkedSignal({source: this.object, computation: (): string | null => null});
    protected readonly vectorFields = vectors;
    protected readonly overridden = computed(() => new Set(this.overrides()
        .filter(override => override.target.source_entity === this.object().key)
        .map(override => override.target.property.kind)));
    protected readonly displayTransform = computed(() => {
        const transform = this.transform();
        const [x, y, z] = transform.rotation;
        return {...transform, rotation: [x * 180 / Math.PI, y * 180 / Math.PI, z * 180 / Math.PI] as Vec3};
    });

    protected commitName(): void {
        if (this.disabled()) return;
        const name = this.name().name.trim();
        if (!name || /\p{Cc}/u.test(name) || new TextEncoder().encode(name).length > 1_024) {
            this.name.set({name: this.object().name});
            this.error.set('Use a visible object name up to 1,024 UTF-8 bytes.');
            return;
        }
        this.error.set(null);
        this.name.set({name});
        if (name !== this.object().name) this.set('name', {kind: 'name', value: name});
    }

    protected change(field: keyof Transform, change: Vector3Change): void {
        const value = field === 'rotation' ? change.value * Math.PI / 180 : change.value;
        if (this.disabled() || !Number.isFinite(Math.fround(value))) return;
        this.transform.update(current => {
            const vector: [number, number, number] = [...current[field]];
            vector[change.axis] = value;
            return {...current, [field]: vector};
        });
    }

    protected commit(field: VectorField): void {
        const value = this.transform()[field.key], previous = this.object().transform[field.key];
        if (!this.disabled() && value.some((component, axis) => Math.fround(component) !== Math.fround(previous[axis]))) {
            this.set(field.kind, {kind: 'vector', value});
        }
    }

    protected cancel(): void {
        this.transform.set(this.object().transform);
    }

    protected revert(kind: PrefabVariantPropertyKind): void {
        if (!this.disabled()) this.edited.emit({
            type: 'revert_variant_override', target: {source_entity: this.object().key, property: {kind}},
        });
    }

    private set(kind: PrefabVariantPropertyKind, value: LinkedPrefabValue): void {
        this.edited.emit({type: 'set_variant_override', target: {source_entity: this.object().key, property: {kind}}, value});
    }
}
