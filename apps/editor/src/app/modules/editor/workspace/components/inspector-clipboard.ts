import {computed, inject, linkedSignal, Service} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ComponentRecord} from '../../../../core/editor/editor-components';

export type PropertyValue = string | number | boolean;
interface CopiedProperty {
    readonly key: string;
    readonly value: PropertyValue;
}

// Entity references and asset IDs are meaningful only in the originating scene.
@Service()
export class InspectorClipboard {
    private readonly editor = inject(EditorService, {optional: true});
    private readonly scene = computed(() =>
        (this.editor?.workspaceGeneration?.() ?? 0) + '/' + (this.editor?.snapshot?.()?.active_scene_id ?? ''));
    private readonly copiedProperty = linkedSignal<string, CopiedProperty | null>({source: this.scene, computation: () => null});
    private readonly component = linkedSignal<string, ComponentRecord | null>({source: this.scene, computation: () => null});

    readonly property = this.copiedProperty.asReadonly();

    copyProperty(key: string, value: PropertyValue): void {
        this.copiedProperty.set({key, value});
    }

    restriction(component: ComponentRecord): string | null {
        const data = component.data;
        if (data.kind === 'mesh_renderer' && data.material?.source_graph)
            return 'Edit linked colors in the Material Graph. Individual editable values can still be copied.';
        if (data.kind === 'collider' && (data.collider.kind === 'heightfield' || data.collider.kind === 'particle_surface' ||
            data.collider.kind === 'convex_hull' || data.collider.kind === 'static_tri_mesh'))
            return 'Baked collider geometry belongs to its source object.';
        return null;
    }

    copy(source: ComponentRecord): void {
        if (this.restriction(source)) return;
        this.component.set(structuredClone(source));
    }

    compatible(target: ComponentRecord): ComponentRecord | null {
        const source = this.component();
        if (!source || source.data.kind !== target.data.kind || this.restriction(target)) return null;
        const from = source.data;
        const to = target.data;
        if (from.kind === 'script' && to.kind === 'script' && (from.settings.script_id !== to.settings.script_id ||
            from.settings.config_version !== to.settings.config_version)) return null;
        if (from.kind === 'native_behavior' && to.kind === 'native_behavior' && from.behavior.kind !== to.behavior.kind) return null;
        return source;
    }
}
