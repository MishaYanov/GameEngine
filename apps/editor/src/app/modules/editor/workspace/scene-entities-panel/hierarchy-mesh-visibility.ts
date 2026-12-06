import {computed, inject, Injectable, signal} from '@angular/core';
import type {EntityKey} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';

function sameKeys(a: ReadonlySet<EntityKey>, b: ReadonlySet<EntityKey>): boolean {
    return a.size === b.size && [...a].every(key => b.has(key));
}

@Injectable()
export class HierarchyMeshVisibility {
    private readonly viewport = inject(ViewportEditorService, {optional: true});
    private readonly editor = inject(EditorService, {optional: true});
    private readonly pending = signal(false);
    private readonly state = computed(() => this.viewport?.state?.());
    readonly available = computed(() => !!this.state() && !!this.editor);
    readonly editable = computed(() => !this.pending() && this.state()?.settings?.view === 'scene' &&
        this.editor?.snapshot()?.mode === 'edit');
    readonly hidden = computed(() => new Set(this.state()?.hidden_meshes), {equal: sameKeys});
    readonly locked = computed(() => new Set(this.state()?.pick_locked_meshes), {equal: sameKeys});

    label(key: EntityKey, picking: boolean): string {
        if (picking) return this.locked().has(key) ? 'Allow picking in Scene view' : 'Lock picking in Scene view';
        return this.hidden().has(key) ? 'Show mesh in Scene view' : 'Hide mesh in Scene view';
    }

    async toggle(key: EntityKey, picking: boolean): Promise<void> {
        const snapshot = this.editor?.snapshot();
        const generation = this.state()?.workspace_generation;
        if (!this.viewport || !this.editor || !snapshot || !this.editable() || generation == null) return;
        this.pending.set(true);
        try {
            await this.viewport.action({
                type: 'set_mesh_restriction', key, picking, scene_id: snapshot.active_scene_id,
                expected_generation: generation,
                restricted: !(picking ? this.locked() : this.hidden()).has(key),
            });
        } finally {
            this.pending.set(false);
        }
    }
}
