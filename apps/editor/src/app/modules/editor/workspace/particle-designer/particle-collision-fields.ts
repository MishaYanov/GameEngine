import {Component, computed, inject, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ParticleCollisionDraft} from '../../../../core/editor/particle-emitter.models';

@Component({
    selector: 'editor-particle-collision-fields',
    imports: [FormField],
    templateUrl: './particle-collision-fields.html',
})
export class ParticleCollisionFields {
    readonly fields = input.required<FieldTree<ParticleCollisionDraft>>();
    private readonly editor = inject(EditorService, {optional: true});
    protected readonly namedLayers = computed(() => this.editor?.snapshot()?.project.physics_layers?.layers.filter(layer => !layer.archived) ?? []);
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
