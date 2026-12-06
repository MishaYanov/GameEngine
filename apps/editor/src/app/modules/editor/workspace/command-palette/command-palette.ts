import {Component, computed, input, linkedSignal, model, output} from '@angular/core';
import {EDITOR_ACTIONS, type EditorActionId} from '../../../../core/editor/editor-actions';
import {editorShortcutLabel} from '../../../../core/editor/editor-keymap';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import type {DialogSettings} from '../../../../shared/components/dialog/dialog-settings';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import type {Config} from '../../../../shared/models/config.model';

const commandIds = (Object.keys(EDITOR_ACTIONS) as EditorActionId[]).filter(id => id !== 'palette.open');

@Component({
    selector: 'editor-command-palette',
    imports: [EditorDialog, EditorSearchPicker],
    styles: [`
        .scopes {display: flex; gap: var(--space-1); flex-wrap: wrap; margin-block-end: var(--space-2)}
        button {font: inherit; font-size: var(--font-size-xs); color: var(--color-text-secondary);
            background: transparent; border: 1px solid transparent; border-radius: var(--radius-sm);
            padding-inline: var(--space-2); min-height: 28px}
        button:hover {background: var(--color-control-hover)}
        button[aria-pressed=true] {color: var(--color-text); background: var(--color-selected); border-color: var(--color-selection-edge)}
    `],
    template: `
        <editor-dialog title="Command Palette" [(open)]="open" [config]="config"
                       [renderFields]="false" (closed)="runPending()">
            @if (open()) {
                <div class="scopes" role="group" aria-label="Search in">
                    @for (category of categories; track category) {
                        <button type="button" [attr.aria-pressed]="scope() === category" (click)="scope.set(category)">{{category}}</button>
                    }
                </div>
                <editor-search-picker label="Search workspace" placeholder="Type a name, path or command…"
                                      [options]="results()" [resultLimit]="80" [expanded]="true" [autofocus]="true" [rankLabels]="true"
                                      (picked)="choose($event)"/>
            }
        </editor-dialog>
    `,
})
export class CommandPalette {
    readonly open = model(false);
    readonly canRun = input.required<(id: EditorActionId) => boolean>();
    readonly disabledReason = input<(id: EditorActionId) => string>(() => 'Unavailable in this workspace');
    readonly destinations = input<() => readonly SearchPickerOption[]>(() => []);
    readonly context = input('');
    readonly destinationRequested = output<string>();
    readonly commandRequested = output<EditorActionId>();
    protected readonly config: Config<DialogSettings> = {
        draggable: false, resizable: false, expandable: false, closeOnBackdrop: true,
    };
    protected readonly commands = computed<readonly SearchPickerOption[]>(() => {
        const canRun = this.canRun();
        return commandIds.map(id => {
            const shortcut = editorShortcutLabel(id);
            const disabled = !canRun(id);
            const action = EDITOR_ACTIONS[id];
            const category = {
                editor: 'Workspace', create: 'Create', workspace: 'Editor', viewport: 'Scene view',
            }[action.target];
            const description = [category, shortcut, disabled ? this.disabledReason()(id) : '']
                .filter(Boolean).join(' · ');
            return {
                id,
                label: action.label,
                description,
                keywords: [id.replace(/[._-]/g, ' '), 'aliases' in action && action.aliases].filter(Boolean).join(' '),
                disabled,
            };
        });
    });
    protected readonly categories = ['All', 'Commands', 'Objects', 'Assets', 'Bookmarks', 'Settings'] as const;
    protected readonly scope = linkedSignal({source: this.open, computation: (): typeof this.categories[number] => 'All'});
    private readonly recent = linkedSignal({source: this.context, computation: (): string[] => []});
    protected readonly results = computed(() => {
        if (!this.open()) return [];
        const scope = this.scope();
        const prefix = scope === 'Settings' ? 'settings:' : scope.slice(0, -1).toLowerCase() + ':';
        const items = scope === 'All' ? [...this.commands(), ...this.destinations()()] :
            scope === 'Commands' ? this.commands() : this.destinations()().filter(item => item.id.startsWith(prefix));
        const recent = this.recent();
        if (!recent.length) return items;
        const byId = new Map(items.map(item => [item.id, item]));
        return [
            ...recent.flatMap(id => {
                const item = byId.get(id);
                return item ? [{...item, description: 'Recent · ' + item.description}] : [];
            }),
            ...items.filter(item => !recent.includes(item.id)),
        ];
    });
    private pendingCommand: {id: string; context: string} | null = null;

    protected choose(value: string): void {
        if (!this.open() || this.pendingCommand || !this.results().some(item => item.id === value && !item.disabled)) return;
        this.pendingCommand = {id: value, context: this.context()};
        this.open.set(false);
    }

    protected runPending(): void {
        const pending = this.pendingCommand;
        this.pendingCommand = null;
        if (!pending || pending.context !== this.context()) return;
        const id = pending.id;
        const command = commandIds.find(item => item === id);
        if (command ? !this.canRun()(command) : !this.destinations()().some(item => item.id === id && !item.disabled)) return;
        this.recent.update(items => [id, ...items.filter(item => item !== id)].slice(0, 8));
        if (command) this.commandRequested.emit(command);
        else this.destinationRequested.emit(id);
    }
}
