import {Component, input, linkedSignal, output} from '@angular/core';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

/** A failed command must not resize the native scene or move the control that issued it. */
@Component({
    selector: 'editor-action-error',
    imports: [EditorIcon],
    template: `
        @if (!closed()) {
            <div class="error-panel" data-viewport-tool>
                <div role="alert">
                    {{ message() }}
                    <ng-content/>
                </div>
                @if (dismissible()) {
                    <button type="button" aria-label="Dismiss error" title="Dismiss error" (click)="dismiss()">
                        <editor-icon name="close"/>
                    </button>
                }
            </div>
        }
    `,
    styleUrl: './action-error.scss',
})
export class ActionError {
    readonly message = input.required<string>();
    readonly dismissible = input(true);
    readonly dismissed = output<void>();
    protected readonly closed = linkedSignal({source: this.message, computation: () => false});

    protected dismiss(): void {
        this.closed.set(true);
        this.dismissed.emit();
    }
}
