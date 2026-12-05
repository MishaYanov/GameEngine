import {Component, computed, inject, input, output, signal} from '@angular/core';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {HierarchyPreferences, type HierarchyFilter} from './hierarchy-preferences';

@Component({
    selector: 'editor-hierarchy-filters',
    imports: [EditorIcon],
    template: `
        <section aria-label="Saved hierarchy filters">
            <form (submit)="$event.preventDefault(); save()">
                <input aria-label="Filter name" placeholder="Filter name" maxlength="48" required
                       #nameInput [value]="name()" (input)="name.set(nameInput.value)"/>
                <button type="submit" [disabled]="!name().trim() || (!query().trim() && !type())">
                    {{ replacing() ? 'Replace' : 'Save' }}
                </button>
            </form>
            @if (!query().trim() && !type()) {
                <small>Search or choose a type to save a filter.</small>
            }
            @for (filter of preferences.filters(); track filter.name) {
                <div>
                    <button type="button" class="name" [title]="filter.query + ' ' + filter.type"
                            [attr.aria-pressed]="query() === filter.query && type() === filter.type"
                            (click)="applied.emit(filter)">{{ filter.name }}</button>
                    <button type="button" [attr.aria-label]="'Remove filter ' + filter.name"
                            (click)="preferences.remove(filter.name)"><editor-icon name="trash"/></button>
                </div>
            }
        </section>
    `,
    styles: [`
        :host {min-height: 0; flex: 0 1 auto; overflow: auto; max-height: 35%}
        section {display: grid; gap: var(--space-1); padding: var(--space-2); border-bottom: 1px solid var(--color-pane-edge)}
        form, div {display: flex; gap: var(--space-1); min-width: 0}
        button, input {font: inherit; font-size: var(--font-size-xs); color: var(--color-text);
            background: var(--color-control); border: 1px solid var(--color-border-strong);
            border-radius: var(--radius-sm); min-height: 26px; padding-inline: var(--space-2)}
        input, .name {flex: 1; min-width: 0}
        .name {text-align: start; overflow: hidden; white-space: nowrap; text-overflow: ellipsis}
        button[aria-pressed=true] {background: var(--color-selected); border-color: var(--color-selection-edge)}
        button:enabled:hover {background: var(--color-control-hover)}
        button:disabled {color: var(--color-text-disabled)}
        small {font-size: var(--font-size-xs); color: var(--color-text-secondary)}
    `],
})
export class HierarchySavedFilters {
    readonly query = input.required<string>();
    readonly type = input.required<string>();
    readonly applied = output<HierarchyFilter>();
    protected readonly preferences = inject(HierarchyPreferences);
    protected readonly name = signal('');
    protected readonly replacing = computed(() => this.preferences.filters().some(filter => filter.name === this.name().trim()));

    protected save(): void {
        this.preferences.save({name: this.name(), query: this.query(), type: this.type()});
        this.name.set('');
    }
}
