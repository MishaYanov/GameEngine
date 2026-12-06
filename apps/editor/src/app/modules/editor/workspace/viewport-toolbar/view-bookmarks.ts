import {Component, computed, inject, Injectable, input, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import type {ViewBookmark} from '../../../../core/editor/viewport-editor.models';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {isConfigObject} from '../../../../shared/models/config.model';

interface Entry {name: string; view: ViewBookmark}
interface Settings {entries: Entry[]}

function valid(value: unknown): value is ViewBookmark {
    if (!isConfigObject(value)) return false;
    const {scene_id, projection, plane, pivot, yaw, pitch, distance, ortho_height, vertical_fov, near, far} = value;
    return typeof scene_id === 'string' && !!scene_id &&
        (projection === 'perspective' || projection === 'orthographic') &&
        (plane === 'xz' || plane === 'xy' || plane === 'yz') &&
        Array.isArray(pivot) && pivot.length === 3 && pivot.every(Number.isFinite) &&
        [yaw, pitch, distance, ortho_height, vertical_fov, near, far].every(Number.isFinite) &&
        typeof pitch === 'number' && Math.abs(pitch) <= 1.571 &&
        typeof distance === 'number' && distance > 0 && typeof ortho_height === 'number' && ortho_height > 0 &&
        typeof vertical_fov === 'number' && vertical_fov > 0 && vertical_fov < Math.PI &&
        typeof near === 'number' && near > 0 && typeof far === 'number' && far > near;
}

export function readBookmarks(value: unknown): Settings {
    const entries: Entry[] = [];
    if (isConfigObject(value) && Array.isArray(value['entries'])) {
        for (const entry of value['entries']) {
            if (!isConfigObject(entry)) continue;
            const {name, view} = entry;
            if (typeof name !== 'string' || !name.trim() || !valid(view) ||
                entries.some(e => e.name === name && e.view.scene_id === view.scene_id)) continue;
            entries.push({name, view});
        }
    }
    return {entries};
}

@Injectable()
export class ViewBookmarks {
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly config = signal<Partial<Settings>>({});
    private readonly scene = computed(() => this.editor.snapshot()?.active_scene_id);
    readonly entries = computed(() => (this.config().entries ?? []).filter(item => item.view.scene_id === this.scene()));
    readonly current = computed(() => {
        const state = this.viewport.state();
        return state?.settings.view === 'scene' && state.workspace_generation != null &&
            state.bookmark?.scene_id === this.scene() && !this.editor.playing() && !this.viewport.authoringGesture() &&
            !this.viewport.pending() ? state.bookmark : undefined;
    });

    constructor() {
        inject(EditorComponentService).connectConfig<Settings>(() => 'editor.view-bookmarks', this.config, {entries: []}, readBookmarks);
    }

    save(label: string): boolean {
        const name = label.trim();
        const view = this.current();
        if (!view || !name) return false;
        this.config.update(value => {
            const entries = [...value.entries ?? []];
            const index = entries.findIndex(item => item.name === name && item.view.scene_id === view.scene_id);
            entries[index < 0 ? entries.length : index] = {name, view};
            return {entries};
        });
        return true;
    }

    remove(entry: Entry): void {
        this.config.update(value => ({entries: value.entries?.filter(item => item !== entry)}));
    }

    visit(name: string): void {
        const entry = this.entries().find(item => item.name === name);
        const generation = this.viewport.state()?.workspace_generation;
        if (!entry || !this.current() || generation == null) return;
        // Native errors are displayed by the viewport's existing action error outlet.
        void this.viewport.action({
            type: 'restore_bookmark', expected_generation: generation, bookmark: entry.view,
        }).catch(() => undefined);
    }
}

@Component({
    selector: 'editor-view-bookmarks',
    template: `
        @if (bookmarks; as views) {
            <form (submit)="$event.preventDefault(); save()" aria-label="Scene bookmarks">
                <label>Bookmarks
                    <input #field aria-label="Bookmark name" maxlength="64" placeholder="Name this view"
                           [value]="name()" (input)="name.set(field.value)"/>
                </label>
                <button type="submit" [disabled]="disabled() || !views.current() || !name().trim()">
                    {{ replacing() ? 'Replace view' : 'Save view' }}
                </button>
                @for (entry of views.entries(); track entry.name) {
                    <span>
                        <button type="button" [title]="entry.name + ' · ' + entry.view.projection"
                                [disabled]="disabled() || !views.current()" (click)="views.visit(entry.name)">{{entry.name}}</button>
                        <button type="button" [attr.aria-label]="'Remove bookmark ' + entry.name" (click)="views.remove(entry)">×</button>
                    </span>
                }
            </form>
        }
    `,
    styles: [`
        :host {flex: 1 0 100%; min-width: 0}
        form, label, span {display: flex; align-items: center; gap: var(--space-1); min-width: 0}
        form {flex-wrap: wrap; border-bottom: 1px solid var(--color-pane-edge); padding-bottom: var(--space-1)}
        label {font-size: var(--font-size-xs); color: var(--color-text-secondary)}
        input, button {background: var(--color-control); color: var(--color-text); border: 1px solid var(--color-border-strong);
            font: inherit; font-size: var(--font-size-xs); border-radius: var(--radius-sm); min-height: 26px; min-width: 0;
            padding-inline: var(--space-2); max-width: 13rem; white-space: nowrap; overflow: hidden; text-overflow: ellipsis}
        input {background: var(--color-input)}
        button:enabled:hover {background: var(--color-control-hover)}
        button:disabled {color: var(--color-text-disabled)}
    `],
})
export class ViewBookmarkControls {
    readonly disabled = input(false);
    protected readonly bookmarks = inject(ViewBookmarks, {optional: true});
    protected readonly name = signal('');
    protected readonly replacing = computed(() => this.bookmarks?.entries().some(entry => entry.name === this.name().trim()));

    protected save(): void {
        if (!this.disabled() && this.bookmarks?.save(this.name())) this.name.set('');
    }
}
