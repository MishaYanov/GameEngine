import {inject, Injectable, signal} from '@angular/core';
import {WorkspaceLayoutPreferences, type DockEdge, type WorkspaceDock} from './workspace-layout-preferences';

function panelTitle(target: EventTarget | null): WorkspaceDock | null {
    if (!(target instanceof Element) || !target.closest('.pane-title h2')) return null;
    if (target.closest('editor-assets-panel')) return 'assets';
    if (target.closest('scene-entities-panel')) return 'hierarchy';
    if (target.closest('.workspace-authoring-drawer, editor-runtime-inspector')) return 'details';
    return null;
}

@Injectable()
export class PanelDocking {
    private readonly layout = inject(WorkspaceLayoutPreferences);
    readonly dragging = signal<WorkspaceDock | null>(null);
    readonly maximized = signal<WorkspaceDock | null>(null);
    readonly edges: readonly DockEdge[] = ['left', 'right', 'top', 'bottom'];

    start(event: DragEvent): void {
        const panel = panelTitle(event.target);
        if (!panel || !event.dataTransfer) return;
        event.dataTransfer.setData('application/x-editor-panel', panel);
        event.dataTransfer.effectAllowed = 'move';
        this.dragging.set(panel);
    }

    drop(event: DragEvent, edge: DockEdge): void {
        const panel = this.dragging();
        if (!panel || event.dataTransfer?.getData('application/x-editor-panel') !== panel) return;
        event.preventDefault();
        this.layout.dock(panel, edge);
        this.maximized.set(null);
        this.dragging.set(null);
    }

    zoom(event: MouseEvent): void {
        const panel = panelTitle(event.target);
        if (panel) this.maximized.update(active => active === panel ? null : panel);
    }
}
