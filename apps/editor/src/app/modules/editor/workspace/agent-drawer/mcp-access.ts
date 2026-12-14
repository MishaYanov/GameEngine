import {Component, DestroyRef, inject} from '@angular/core';
import {McpAccessSession} from './mcp-access-session';

@Component({
    selector: 'editor-mcp-access',
    templateUrl: './mcp-access.html',
    styles: [`
        :host { display: block; margin-block-start: var(--space-3); }
        details { display: block; }
        summary { cursor: pointer; }
        .controls { display: flex; flex-wrap: wrap; gap: var(--space-2); }
        label { display: block; }
        textarea {
            box-sizing: border-box;
            inline-size: 100%;
            background: var(--color-control);
            color: var(--color-text);
            resize: vertical;
        }
    `],
})
export class McpAccess {
    protected readonly session = inject(McpAccessSession);
    protected readonly requester = inject(DestroyRef);
}
