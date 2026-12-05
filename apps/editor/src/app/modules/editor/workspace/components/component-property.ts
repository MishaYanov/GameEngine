import {Component, computed, contentChild, inject, input, signal} from '@angular/core';
import {FormField} from '@angular/forms/signals';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {InspectorClipboard, type PropertyValue} from './inspector-clipboard';

@Component({
    selector: 'editor-property',
    imports: [EditorIcon],
    template: `
        <ng-content/>
        @if (modified()) {
            <button type="button" class="reset" [attr.aria-label]="'Reset ' + label()"
                    [title]="'Modified · Reset ' + label() + ' to ' + (defaultValue() === '' ? 'empty' : defaultValue())"
                    (click)="reset()"><editor-icon name="undo"/></button>
        }
        <button #more type="button" class="more" [attr.aria-expanded]="expanded()"
                [attr.aria-label]="label() + ' value actions'" title="Copy or paste this value"
                (click)="expanded.set(!expanded())">⋯</button>
        @if (expanded()) {
            <div class="actions" (keydown.escape)="$event.stopPropagation(); expanded.set(false); more.focus()">
                <button type="button" (click)="copy()">Copy value</button>
                <button type="button" [disabled]="!compatible()" (click)="paste()">Paste value</button>
                <small role="status">{{ message() }}</small>
            </div>
        }
    `,
    styleUrl: './component-property.scss',
    host: {'[class.modified]': 'modified()'},
})
export class ComponentProperty {
    readonly property = input.required<string>();
    readonly defaultValue = input.required<PropertyValue>();
    private readonly binding = contentChild.required(FormField);
    private readonly clipboard = inject(InspectorClipboard);
    protected readonly label = computed(() => this.property().replace(/([a-z])([A-Z])/g, '$1 $2').replace(/[._]/g, ' ').toLowerCase());
    protected readonly expanded = signal(false);
    protected readonly message = signal('');
    protected readonly modified = computed(() => {
        const value = this.binding().state().value();
        const initial = this.defaultValue();
        const numeric = ['decimal', 'numeric'].includes(this.binding().element.inputMode);
        return value !== initial && !(numeric && typeof value === 'string' && typeof initial === 'string' &&
            value.trim() && initial.trim() && Number(value) === Number(initial));
    });
    protected readonly compatible = computed(() => {
        const copied = this.clipboard.property();
        if (copied?.key !== this.property() || typeof copied.value !== typeof this.defaultValue()) return null;
        const control = this.binding().element;
        if (control instanceof HTMLSelectElement && !Array.from(control.options).some(option =>
            !option.disabled && option.value === copied.value)) return null;
        return copied;
    });

    protected reset(): void {
        const state = this.binding().state();
        state.value.set(this.defaultValue());
        state.focusBoundControl();
        this.message.set('Default restored');
    }

    protected copy(): void {
        const value = this.binding().state().value();
        if (typeof value !== 'string' && typeof value !== 'boolean' && typeof value !== 'number') return;
        this.clipboard.copyProperty(this.property(), value);
        this.message.set('Value copied');
    }

    protected paste(): void {
        const copied = this.compatible();
        if (!copied) return;
        this.binding().state().value.set(copied.value);
        this.binding().state().focusBoundControl();
        this.message.set('Pasted into draft');
    }
}
