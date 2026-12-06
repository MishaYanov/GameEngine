import {Component, computed, effect, inject, input, signal, untracked} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneEditingService} from '../scene-editing.service';
import {WorkspaceDraftReview} from '../workspace-draft-review';

interface History {
    revision: number;
    cursor: number;
    entries: readonly (readonly [string, string])[];
}

@Component({
    selector: 'editor-edit-history',
    template: `
        <p>Choose a state to undo or redo the edits between here and there.</p>
        @if (message()) {
            <p role="status">{{ message() }}</p>
        }
        @if (history(); as stack) {
            <ol aria-label="Edit history">
                @for (entry of rows(); track $index) {
                    <li>
                        <button
                            type="button"
                            [attr.aria-current]="stack.cursor === $index ? 'step' : null"
                            [class.future]="$index > stack.cursor"
                            [disabled]="!ready() || stack.cursor === $index"
                            (click)="restore($index)"
                        >
                            <span>{{ entry[1] }}</span><small>{{ entry[0] }}</small>
                            @if (stack.cursor === $index) {
                                <strong>Current</strong>
                            }
                        </button>
                    </li>
                }
            </ol>
        }
    `,
    styles: [
        `
            p,
            small {
                color: var(--color-text-secondary);
            }
            ol {
                padding: 0;
                list-style: none;
            }
            button {
                display: grid;
                grid-template-columns: 1fr auto;
                width: 100%;
                text-align: start;
                padding: 6px 9px;
                background: transparent;
                border: 0;
                border-radius: var(--radius-sm);
            }
            button:enabled:hover {
                background: var(--color-control-hover);
            }
            button[aria-current] {
                background: var(--color-selected);
                color: var(--color-text);
                opacity: 1;
            }
            span,
            small {
                overflow: hidden;
                text-overflow: ellipsis;
                white-space: nowrap;
                grid-column: 1;
            }
            strong {
                grid-row: 1 / span 2;
                grid-column: 2;
                align-self: center;
                font-size: var(--font-size-xs);
            }
            .future {
                color: var(--color-text-secondary);
            }
        `,
    ],
})
export class EditHistory {
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly editing = inject(SceneEditingService);
    private readonly drafts = inject(WorkspaceDraftReview);
    readonly blocked = input(false);
    protected readonly history = signal<History | null>(null);
    protected readonly rows = computed(() => [['', 'Oldest available state'], ...(this.history()?.entries ?? [])]);
    protected readonly message = signal('');
    private readonly busy = signal(false);
    private readonly revision = computed(() => this.editor.snapshot()?.revision);
    private readonly generation = computed(() => this.viewport.state()?.workspace_generation);
    protected readonly ready = computed(
        () =>
            !this.blocked() &&
            !this.busy() &&
            !this.editor.playing() &&
            !this.editor.pending() &&
            this.editing.ready() &&
            !this.editor.snapshot()?.transaction &&
            this.history()?.revision === this.revision(),
    );

    constructor() {
        effect((cleanup) => {
            const generation = this.generation();
            const revision = this.revision();
            if (this.busy()) return;
            let active = true;
            cleanup(() => (active = false));
            if (generation == null || revision == null) {
                this.history.set(null);
                return;
            }
            void untracked(() => invoke<History>('editor_edit_history', {workspaceGeneration: generation})).then(
                (stack) => {
                    if (active && stack.revision === revision) this.history.set(stack);
                },
                (error) => {
                    if (active) this.message.set(String(error));
                },
            );
        });
    }

    protected async restore(target: number): Promise<void> {
        const stack = this.history();
        if (!stack || !this.ready() || target < 0 || target > stack.entries.length) return;
        const generation = this.editor.workspaceGeneration();
        this.busy.set(true);
        this.message.set('');
        try {
            await this.drafts.run(this.drafts.capture(), async () => {
                const completed = await this.editing.withCommittedEdit(async () => {
                    let revision = stack.revision;
                    const type = target < stack.cursor ? 'undo' : 'redo';
                    const steps = Math.abs(target - stack.cursor);
                    for (let i = 0; i < steps; i++) {
                        if (
                            this.revision() !== revision ||
                            this.blocked() ||
                            this.editor.playing() ||
                            this.editor.workspaceGeneration() !== generation
                        )
                            throw new Error('History changed. Check the current state before continuing.');
                        this.message.set(`Restoring edit ${i + 1} of ${steps}…`);
                        revision = (await this.editor.execute({type}, generation, revision)).revision;
                    }
                });
                this.message.set(
                    completed ? '' : this.editing.error() || 'History stopped at the last successful edit.',
                );
            });
        } catch (error) {
            this.message.set(String(error));
        } finally {
            this.busy.set(false);
        }
    }
}
