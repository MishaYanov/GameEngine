import {Component, computed, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {UiWidget} from '../../../../core/editor/ui-document.models';
import {UiEditorService} from './ui-editor.service';
import {repeatLayout} from './widget-layout';

@Component({
    selector: 'editor-repeat-widget',
    imports: [FormField],
    templateUrl: './repeat-widget.html',
    styleUrl: './repeat-widget.scss',
})
export class RepeatWidget {
    readonly widget = input.required<UiWidget>();
    readonly disabled = input(false);
    protected readonly workspace = inject(UiEditorService);
    protected readonly open = signal(false);
    protected readonly draft = linkedSignal(() => ({
        mode: 'vertical', count: '4', distance: String(this.widget().size[1] + 8), pattern: '',
    }));
    protected readonly fields = form(this.draft);
    protected readonly preview = computed(() => {
        const document = this.workspace.document();
        if (!document) return null;
        const result = repeatLayout(document, this.widget(), this.draft());
        if (typeof result === 'string') return {error: result};
        const added = result.widgets.slice(document.widgets.length);
        const sample = this.draft().pattern && added.find(item => item.binding?.source === 'gameplay')?.binding?.target;
        return {error: '', message: 'Adds ' + added.length + ' widgets including children in one undo step.' +
            (sample ? ' Item 2 uses ' + sample + '.' : '')};
    });

    protected chooseMode(mode: string): void {
        const [width, height] = this.widget().size;
        const distance = mode === 'radial' ? Math.max(width, height) : mode === 'horizontal' ? width : height;
        this.draft.update(draft => ({...draft, mode, distance: String(Math.min(16384, distance + 8))}));
    }

    protected apply(): void {
        if (this.disabled() || this.preview()?.error) return;
        this.workspace.repeat(this.widget(), this.draft());
        this.open.set(false);
    }
}
