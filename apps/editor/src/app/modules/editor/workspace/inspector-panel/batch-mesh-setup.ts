import {Component, computed, input, output, signal} from '@angular/core';
import type {SceneEntity, Vec3} from '../../../../core/editor/editor.models';
import type {MeshSetupEdit} from '../scene-editing.service';

const MAX_BATCH_MESHES = 64;

@Component({
    selector: 'editor-batch-mesh-setup',
    templateUrl: './batch-mesh-setup.html',
    styles: [`
        fieldset {display: grid; gap: var(--space-2); min-width: 0; margin: var(--space-2);}
        p {margin: 0;}
        label {display: flex; align-items: center; gap: var(--space-1);}
        button {justify-self: start;}
    `],
})
export class BatchMeshSetup {
    readonly objects = input.required<readonly SceneEntity[]>();
    readonly editable = input(false);
    readonly applied = output<MeshSetupEdit>();
    protected readonly changeColor = signal(false);
    protected readonly addColliders = signal(false);
    protected readonly color = signal('#ffffff');
    protected readonly invalidSelection = computed(() => this.objects().length < 2 || this.objects().length > MAX_BATCH_MESHES ||
        this.objects().some(object => !object.renderable || object.terrain_tile || object.water_surface || object.biome_provenance));
    protected readonly graphColor = computed(() => this.objects().some(object => object.material?.source_graph));
    protected readonly eligibleColliders = computed(() => this.objects().filter(object => !object.collider).length);
    protected readonly animatedTarget = computed(() => this.objects().some(object => !object.collider && (object.animation || object.animator)));
    protected readonly updateColor = computed(() => this.changeColor() && !this.graphColor());
    protected readonly updateColliders = computed(() => this.addColliders() && !this.animatedTarget() && this.eligibleColliders() > 0);

    protected apply(): void {
        if (!this.editable() || this.invalidSelection() || !(this.updateColor() || this.updateColliders())) return;
        const value = this.color();
        if (!/^#[\da-f]{6}$/i.test(value)) return;
        const byte = (offset: number) => Number.parseInt(value.slice(offset, offset + 2), 16) / 255;
        const baseColor: Vec3 | null = this.updateColor() ? [byte(1), byte(3), byte(5)] : null;
        this.applied.emit({base_color: baseColor, add_missing_colliders: this.updateColliders()});
    }
}
