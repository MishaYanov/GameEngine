import {Component, computed, inject, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {GameplayTemplate} from '../../../../core/project/project.service';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';

@Component({
    selector: 'editor-gameplay-wizard',
    imports: [EditorDialog],
    templateUrl: './gameplay-wizard.html',
    styleUrl: './gameplay-wizard.scss',
})
export class GameplayWizard {
    private readonly editor = inject(EditorService);
    private generation = 0;
    private revision = 0;
    protected readonly config = {draggable: false, resizable: false, expandable: false};
    protected readonly open = signal(false);
    protected readonly pending = signal(false);
    protected readonly error = signal('');
    protected readonly template = signal<GameplayTemplate>('gameplay_blank');
    protected readonly snapshot = this.editor.snapshot;
    protected readonly blocked = computed(() => {
        const data = this.snapshot();
        if (!data || data.mode !== 'edit' || data.transaction) return 'Finish editing and stop Play first.';
        if (data.project.gameplay_module || data.project.gameplay_settings != null) {
            return 'This project already has gameplay rules or settings. Existing files are protected.';
        }
        return data.dirty || data.project_dirty || data.scenes.some(s => s.dirty)
            ? 'Use Save All before adding gameplay.' : '';
    });

    show(): void {
        const snapshot = this.snapshot();
        if (!snapshot || this.pending()) return;
        this.generation = this.editor.workspaceGeneration();
        this.revision = snapshot.revision;
        this.error.set('');
        this.template.set('gameplay_blank');
        this.open.set(true);
    }

    protected async create(): Promise<void> {
        if (!this.open() || this.pending() || this.blocked()) return;
        this.pending.set(true);
        this.error.set('');
        try {
            const scope = await this.editor.authoringScope(this.generation);
            if (scope.revision !== this.revision || scope.workspaceGeneration !== this.generation) {
                throw new Error('The project changed. Reopen Project Gameplay and review it again.');
            }
            await this.editor.createGameplayModule(this.template(), scope);
            this.open.set(false);
        } catch (error) {
            this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.pending.set(false);
        }
    }
}
