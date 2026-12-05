import type {ViewportStatus} from '../../../../core/editor/editor.models';
import {Component, input} from '@angular/core';

@Component({
    selector: 'editor-footer',
    templateUrl: './editor-footer.html',
    styleUrl: './editor-footer.scss',
})
export class EditorFooter {
    readonly selectionCount = input(0);
    readonly viewport = input<ViewportStatus | null | undefined>(null);
    readonly hint = input('');
    readonly playing = input(false);
}
