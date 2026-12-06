import {Component, computed, inject, Injectable, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

@Injectable()
export class SceneIsolation {
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly pending = signal(false);
    readonly roots = computed(() => this.viewport.state()?.isolated_roots ?? [], {
        equal: (a, b) => a.length === b.length && a.every((key, i) => key === b[i]),
    });
    readonly active = computed(() => this.roots().length > 0 && this.editor.snapshot()?.mode === 'edit');
    readonly available = computed(() => this.viewport.state()?.settings?.view === 'scene' &&
        this.editor.snapshot()?.mode === 'edit');
    readonly enabled = computed(() => this.available() && !this.pending() && !this.viewport.state()?.gesture &&
        (this.active() || !!this.editor.snapshot()?.selection?.length));

    async toggle(): Promise<void> {
        const snapshot = this.editor.snapshot();
        const generation = this.viewport.state()?.workspace_generation;
        if (!snapshot || !this.enabled() || generation == null) return;
        this.pending.set(true);
        try {
            await this.viewport.action({
                type: 'set_selection_isolation', enabled: !this.active(),
                scene_id: snapshot.active_scene_id, expected_generation: generation,
                expected_revision: snapshot.revision,
            });
        } catch {
            // ViewportEditorService reports the native error in the Scene toolbar.
        } finally {
            this.pending.set(false);
        }
    }
}

@Component({
    selector: 'editor-isolation-status',
    imports: [EditorIcon],
    template: `
        @if (isolation?.active() && isolation?.available()) {
            <button type="button" [disabled]="!isolation?.enabled()" (click)="isolation?.toggle()"
                    aria-label="Exit isolation" title="Exit isolation (/) and restore Scene visibility">
                <editor-icon name="eye"/> Exit isolation
            </button>
        }
    `,
    styles: [`
        :host {display: contents}
        button {
            display: inline-flex; align-items: center; gap: var(--space-1);
            min-height: 26px; padding: 0 var(--space-2); white-space: nowrap;
            border-radius: var(--radius-sm); border: 1px solid var(--color-selection-edge);
            background: var(--color-selected); color: var(--color-text); font: inherit;
        }
        button:enabled:hover {background: var(--color-selected-hover)}
    `],
})
export class SceneIsolationStatus {
    protected readonly isolation = inject(SceneIsolation, {optional: true});
}
