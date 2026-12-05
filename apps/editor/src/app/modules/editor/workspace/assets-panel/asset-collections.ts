import {Component, inject, input, output} from '@angular/core';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {AssetLibrary} from './asset-library';

@Component({
    selector: 'editor-asset-collections',
    imports: [EditorIcon],
    template: `
        <nav aria-label="Asset library">
            <button type="button" [attr.aria-pressed]="library.filter() === 'favorites'" (click)="choose('favorites')">
                <editor-icon name="star"/>Favorites
            </button>
            <button type="button" [attr.aria-pressed]="library.filter() === 'recent'" (click)="choose('recent')">
                <editor-icon name="undo"/>Recent
            </button>
            @if (library.state().collections.length) {
                <h4>Collections</h4>
                @for (item of library.state().collections; track item.name) {
                    <button type="button" [attr.aria-pressed]="library.filter() === 'collection:' + item.name"
                            [title]="item.name" (click)="choose('collection:' + item.name)">
                        <editor-icon name="layers"/><span>{{ item.name }}</span>
                    </button>
                }
            }
            <h4>Folders</h4>
            <button type="button" [attr.aria-pressed]="current() === ''" aria-label="Browse asset root"
                    (click)="navigate.emit('')"><editor-icon name="folder"/>Assets</button>
            @for (folder of folders(); track folder.path) {
                <button type="button" [attr.aria-pressed]="current() === folder.path" [attr.aria-label]="'Browse ' + folder.path"
                        [style.padding-inline-start.px]="8 + folder.depth * 12" [title]="folder.path" (click)="navigate.emit(folder.path)">
                    <editor-icon [name]="current() === folder.path ? 'openFolder' : 'folder'"/><span>{{ folder.label }}</span>
                </button>
            }
        </nav>
    `,
    styles: `
        :host { min-width: 0; border-inline-end: 1px solid var(--color-pane-edge); }
        nav { display: grid; gap: 1px; padding-inline-end: var(--space-2); }
        button { display: flex; align-items: center; gap: var(--space-2); padding: 3px 8px;
            min-width: 0; min-height: var(--layout-control-height); border: 0; background: transparent;
            border-radius: var(--radius-sm); color: var(--color-text); font: inherit; text-align: start; }
        button:hover { background: var(--color-control-hover); }
        button[aria-pressed=true] { background: var(--color-selected); box-shadow: inset 2px 0 var(--color-selection-edge); }
        editor-icon { flex: none; color: var(--color-text-secondary); }
        span { white-space: nowrap; text-overflow: ellipsis; overflow: hidden; }
        h4 { margin: 10px 8px 3px; color: var(--color-text-secondary); font-size: var(--font-size-xs); }
    `,
})
export class AssetCollections {
    protected readonly library = inject(AssetLibrary);
    readonly current = input<string | null>(null);
    readonly folders = input.required<readonly {path: string; label: string | undefined; depth: number}[]>();
    readonly navigate = output<string>();

    protected choose(filter: string): void {
        this.library.filter.set(this.library.filter() === filter ? null : filter);
    }
}
