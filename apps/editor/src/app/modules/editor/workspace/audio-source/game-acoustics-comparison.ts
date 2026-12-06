import {Component, computed, DestroyRef, inject, input, linkedSignal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {SCENE_ACOUSTICS_COMMAND} from '../../../../core/editor/scene-acoustics.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';

@Component({
    selector: 'editor-game-acoustics-comparison',
    template: `
        @if (scope()) {
            <button type="button" [attr.aria-pressed]="bypassed()" [disabled]="blocked() || viewport.pending() > 0"
                    title="Compare room and obstruction effects with dry playback" (click)="toggle()">
                Bypass Acoustics
            </button>
            @if (error(); as message) { <span role="alert">{{ message }}</span> }
        }
    `,
    styles: `
        :host { display: contents; }
        button {
            border: 1px solid var(--color-border-strong);
            border-radius: var(--radius-sm);
            padding: var(--space-1) var(--space-2);
            background: var(--color-control);
            color: var(--color-text);
            font: inherit;
        }
        button[aria-pressed='true'] { background: var(--color-selected); }
        button:disabled { background: var(--color-control-disabled); color: var(--color-text-disabled); }
        [role='alert'] { color: var(--color-danger); }
    `,
})
export class GameAcousticsComparison {
    readonly blocked = input(false);
    private readonly editor = inject(EditorService);
    protected readonly viewport = inject(ViewportEditorService);
    private readonly destroy = inject(DestroyRef);
    protected readonly scope = computed(() => {
        const run = this.viewport.gameStatus()?.run_id;
        if (!run || this.viewport.settings().view !== 'game' || this.editor.viewport()?.attached !== true ||
            !this.editor.capabilities()?.commands?.some(command => command.name === SCENE_ACOUSTICS_COMMAND)) return null;
        return {run, generation: this.editor.workspaceGeneration()};
    }, {equal: (a, b) => a?.run === b?.run && a?.generation === b?.generation});
    protected readonly bypassed = computed(() => this.viewport.settings().acoustics_bypass ?? false);
    protected readonly error = linkedSignal<string | null>(() => { this.scope(); return null; });

    protected async toggle(): Promise<void> {
        const scope = this.scope();
        if (!scope || this.blocked() || this.viewport.pending() > 0) return;
        this.error.set(null);
        try {
            await this.viewport.action({type: 'set_acoustics_bypass', run_id: scope.run, enabled: !this.bypassed()});
        } catch (error) {
            if (!this.destroy.destroyed && this.scope() === scope) {
                this.error.set(error instanceof Error ? error.message : String(error));
            }
        }
    }
}
