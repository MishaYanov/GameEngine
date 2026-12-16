import {Component, computed, inject, input, output, signal} from '@angular/core';
import {CommandBuilder, type SceneEntity, type Transform} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {formatDecimalInput, roundDecimalInput} from '../../../../core/editor/authoring-number';
import {SceneEditingService} from '../scene-editing.service';
import {WorkspaceDraftReview} from '../workspace-draft-review';

@Component({
    selector: 'editor-locked-inspectors',
    template: `
        <button type="button" [disabled]="!canLock()" (click)="lock.emit()">Lock current selection</button>
        <p>
            Keep objects here while inspecting another selection. Edit local transforms directly or select an
            object for its full Inspector.
        </p>
        @if (error()) {
            <p role="alert">{{ error() }}</p>
        }
        @for (item of objects(); track item.key) {
            <section>
                <header>
                    <strong>{{ item.entity?.name || item.key }}</strong>
                    <button type="button" (click)="unlock.emit(item.key)">Unlock</button>
                </header>
                @if (item.entity; as entity) {
                    <button type="button" [disabled]="blocked()" (click)="select.emit(entity.key)">
                        Select in Inspector
                    </button>
                    @for (field of fields; track field) {
                        <fieldset [disabled]="blocked() || !editing.ready()">
                            <legend>
                                {{ field }} {{ field === 'rotation' ? '(°)' : field === 'position' ? '(m)' : '' }}
                            </legend>
                            <div class="axes">
                                @for (axis of axes; track axis; let i = $index) {
                                    <label
                                        >{{ axis
                                        }}<input
                                            type="number"
                                            step="any"
                                            #value
                                            [attr.aria-label]="entity.name + ' ' + field + ' ' + axis"
                                            [value]="display(field, entity.transform[field][i])"
                                            (keydown.escape)="
                                                value.value = display(
                                                    field,
                                                    entity.transform[field][i]
                                                );
                                                value.blur();
                                                $event.stopPropagation()
                                            "
                                            (keydown.enter)="value.blur()"
                                            (change)="change(entity, field, i, value)"
                                    /></label>
                                }
                            </div>
                        </fieldset>
                    }
                    @for (component of entity.component_views; track component.id) {
                        <details #details (toggle)="reveal(component.id, entity.key, details.open)">
                            <summary>
                                {{ component.data.kind.replaceAll('_', ' ') }} ·
                                {{ component.enabled ? 'Enabled' : 'Disabled' }}
                            </summary>
                            @if (expanded(component.id, entity.key)) {
                                <dl>
                                    @for (row of describe(component.data); track $index) {
                                        <dt>{{ row[0] }}</dt>
                                        <dd>{{ row[1] }}</dd>
                                    }
                                </dl>
                            }
                        </details>
                    }
                } @else {
                    <p>Object unavailable in this scene.</p>
                }
            </section>
        }
    `,
    styles: [
        `
            p {
                color: var(--color-text-secondary);
            }
            section {
                border-top: 1px solid var(--color-border);
                padding: 10px 0;
            }
            header {
                display: flex;
                align-items: center;
                justify-content: space-between;
                gap: 6px;
                margin-bottom: 8px;
            }
            strong,
            summary,
            dt,
            dd {
                overflow-wrap: anywhere;
            }
            fieldset {
                padding: 0;
                margin: 10px 0;
                border: 0;
                min-width: 0;
            }
            legend,
            summary {
                text-transform: capitalize;
                margin-bottom: 4px;
            }
            .axes {
                display: grid;
                grid-template-columns: repeat(3, minmax(0, 1fr));
                gap: 5px;
            }
            label {
                display: grid;
                gap: 3px;
                color: var(--axis-x, #ff9395);
            }
            label:nth-child(2) {
                color: var(--axis-y, #92d899);
            }
            label:nth-child(3) {
                color: var(--axis-z, #8fc2ff);
            }
            input {
                min-width: 0;
                width: 100%;
                font-variant-numeric: tabular-nums;
            }
            dl {
                display: grid;
                grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
                gap: 5px;
            }
            dt {
                color: var(--color-text-secondary);
                text-transform: capitalize;
            }
            dd {
                margin: 0;
                text-align: end;
                font-variant-numeric: tabular-nums;
            }
        `,
    ],
})
export class LockedInspectors {
    readonly keys = input.required<readonly string[]>();
    readonly blocked = input(false);
    readonly lock = output<void>();
    readonly unlock = output<string>();
    readonly select = output<string>();
    private readonly editor = inject(EditorService);
    private readonly drafts = inject(WorkspaceDraftReview);
    protected readonly editing = inject(SceneEditingService);
    protected readonly fields = ['position', 'rotation', 'scale'] as const;
    protected readonly axes = ['X', 'Y', 'Z'];
    protected readonly error = signal('');
    private readonly revealed = signal(new Set<string>());
    protected readonly objects = computed(() =>
        this.keys().map((key) => ({
            key,
            entity: this.editor.document()?.entities.find((entity) => entity.key === key),
        })),
    );
    protected readonly canLock = computed(
        () => this.editor.selection().length === 1 && !this.keys().includes(this.editor.selection()[0]),
    );
    protected expanded(id: string, key: string): boolean {
        return this.revealed().has(JSON.stringify([key, id]));
    }
    protected reveal(id: string, key: string, open: boolean): void {
        this.revealed.update((set) => {
            const next = new Set(set);
            const token = JSON.stringify([key, id]);
            if (open) next.add(token);
            else next.delete(token);
            return next;
        });
    }
    protected describe(data: unknown): string[][] {
        const rows: string[][] = [];
        function visit(label: string, value: unknown): void {
            if (rows.length >= 128 || value == null) return;
            if (Array.isArray(value) && value.length <= 4 && value.every((v) => typeof v === 'number')) {
                rows.push([label, value.join(', ')]);
            } else if (typeof value === 'object') {
                for (const [key, child] of Object.entries(value)) {
                    if (rows.length >= 128) break;
                    if (key === 'kind' && !label) continue;
                    const name = key === 'settings' ? '' : key.replaceAll('_', ' ');
                    visit([label, name].filter(Boolean).join(' / '), child);
                }
            } else rows.push([label, String(value)]);
        }
        visit('', data);
        if (rows.length >= 128) rows.push(['More properties', 'Open the full Inspector']);
        return rows;
    }
    protected display(field: keyof Transform, value: number): string {
        return formatDecimalInput(field === 'rotation' ? (value * 180) / Math.PI : value);
    }

    protected async change(
        entity: SceneEntity,
        field: keyof Transform,
        index: number,
        input: HTMLInputElement,
    ): Promise<void> {
        const value = roundDecimalInput(input.valueAsNumber);
        const original = this.display(field, entity.transform[field][index]);
        input.value = original;
        this.error.set('');
        if (!Number.isFinite(value)) {
            this.error.set('Enter a finite number.');
            return;
        }
        if (this.blocked() || value === Number(original)) return;
        const target = this.drafts.capture();
        try {
            await this.drafts.run(target, async () => {
                const ok = await this.editing.withCommittedEdit(async () => {
                    const current = this.editor.document()?.entities.find((item) => item.key === entity.key);
                    const snapshot = this.editor.snapshot();
                    if (
                        !snapshot ||
                        !current ||
                        current.transform[field][index] !== entity.transform[field][index] ||
                        !this.drafts.current(target) ||
                        this.blocked()
                    )
                        throw new Error('The object changed. Review the latest value.');
                    const next = [...current.transform[field]] as [number, number, number];
                    next[index] = field === 'rotation' ? (value * Math.PI) / 180 : value;
                    await this.editor.execute(
                        CommandBuilder.transforms([
                            {key: entity.key, transform: {...current.transform, [field]: next}},
                        ]),
                        target.generation,
                        snapshot.revision,
                    );
                });
                if (!ok) this.error.set(this.editing.error() || 'Finish the current edit and try again.');
            });
        } catch (error) {
            this.error.set(String(error));
        }
    }
}
