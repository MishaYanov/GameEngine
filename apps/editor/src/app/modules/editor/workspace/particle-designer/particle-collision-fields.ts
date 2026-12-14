import {Component, computed, inject, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ParticleCollisionDraft} from '../../../../core/editor/particle-emitter.models';

let nextCapacityHint = 0;

@Component({
    selector: 'editor-particle-collision-fields',
    imports: [FormField],
    templateUrl: './particle-collision-fields.html',
    styles: `
        :host, fieldset { display: grid; gap: .45rem; min-inline-size: 0; }
        label { display: flex; align-items: center; flex-wrap: wrap; gap: .35rem .5rem; }
        input[type="text"] { inline-size: min(100%, 12rem); }
        input[type="checkbox"] { margin: 0; }
        small { color: var(--color-text-secondary); }
        .numeric { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 9rem), 1fr)); }
    `,
})
export class ParticleCollisionFields {
    readonly fields = input.required<FieldTree<ParticleCollisionDraft>>();
    private readonly editor = inject(EditorService, {optional: true});
    protected readonly capacityHint = `particle-capacity-hint-${nextCapacityHint++}`;
    protected readonly namedLayers = computed(() => this.editor?.snapshot()?.project?.physics_layers?.layers.filter(layer => !layer.archived) ?? []);
    protected readonly filters = [{key: 'layers', label: 'Particle layers'}, {key: 'mask', label: 'Collides with'}] as const;

    protected includes(key: 'layers' | 'mask', bit: number): boolean {
        return ((Number(this.fields()[key]().value()) >>> bit) & 1) === 1;
    }

    protected toggle(key: 'layers' | 'mask', bit: number, checked: boolean): void {
        const field = this.fields()[key]().value;
        const bits = Number(field());
        field.set(String((checked ? bits | (1 << bit) : bits & ~(1 << bit)) >>> 0));
    }
}
