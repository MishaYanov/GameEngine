import {Component} from '@angular/core';

@Component({
    selector: 'editor-mark',
    host: {'aria-hidden': 'true'},
    template: `
        <svg viewBox="0 0 40 40" fill="currentColor" focusable="false">
            <path d="M20 1 38 11v17L20 39 2 29V11Zm0 5L8 13l12 7 12-7Zm14 11-12 7v9l12-7Zm-28 0v9l12 7v-9Z"/>
        </svg>
    `,
    styles: `
        :host {display: inline-flex; width: 20px; height: 20px; color: var(--color-selection-edge); flex: none}
        svg {width: 100%; height: 100%}
    `,
})
export class EditorMark {}
