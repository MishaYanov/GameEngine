import type {ViewportStatus} from '../../../../core/editor/editor.models';
import type {ViewportEditorState} from '../../../../core/editor/viewport-editor.models';
import {Component, computed, input, output} from '@angular/core';

@Component({
    selector: 'editor-footer',
    templateUrl: './editor-footer.html',
    styleUrl: './editor-footer.scss',
})
export class EditorFooter {
    readonly performanceRequested = output<void>();
    readonly selectionCount = input(0);
    readonly viewport = input<ViewportStatus | null | undefined>(null);
    readonly hint = input('');
    readonly playing = input(false);
    protected readonly parts = computed(() => this.hint().split(/ {4,}/).map(part => {
        const match = /^(Esc|F|WASD|Mouse|Wheel|Left drag|Middle drag|Right drag|Ctrl\+Shift\+P|\/) +(.+)$/.exec(part);
        return match ? {key: match[1], text: match[2]} : {key: '', text: part};
    }));
}

export function sceneToolHint(state: Pick<ViewportEditorState, 'gesture' | 'settings' | 'transform_preview' | 'isolated_roots'> | null, selected: boolean, measurement: string | null): string {
    if (state?.gesture === 'fly') return 'WASD Move     Mouse Look     Esc Exit';
    const settings = state?.settings;
    const transform = state?.transform_preview?.transform;
    if (transform) {
        const [label, values] = settings?.tool === 'rotate'
            ? ['Rotation °', transform.rotation.map(value => value * 180 / Math.PI)] as const
            : settings?.tool === 'scale' ? ['Scale', transform.scale] as const : ['Position', transform.position] as const;
        return label + '  ' + values.map(value => value.toFixed(2)).join('  ') + '     Esc Cancel';
    }
    if (state?.gesture) return measurement || 'Esc Cancel gesture';
    if (settings?.tool === 'hand') return 'Left drag Pan     Middle drag Orbit     Wheel Zoom';
    if (!selected || !settings) return 'Select an object     Right drag Fly     Ctrl+Shift+P Commands';
    const [hint, step] = settings.tool === 'rotate' ? ['Drag a ring to rotate', settings.rotation_snap_degrees + '°']
        : settings.tool === 'scale' ? ['Drag a handle to scale', settings.scale_snap]
        : [settings.surface_snap ? 'Drag the center onto a surface' : 'Drag an axis to move', settings.move_snap];
    const isolate = state?.isolated_roots?.length ? 'Exit isolation' : 'Isolate';
    return hint + (settings.snap ? ' · Snap ' + step : '') + '     F Frame     / ' + isolate;
}
