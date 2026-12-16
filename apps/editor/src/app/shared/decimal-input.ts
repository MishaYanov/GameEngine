import {computed, Directive, ElementRef, inject, input, linkedSignal, model, output, signal} from '@angular/core';
import type {FormValueControl} from '@angular/forms/signals';
import {formatDecimalInput, parseF32, roundDecimalInput} from '../core/editor/authoring-number';

function display(value: string | number): string {
    if (typeof value === 'number' && !Number.isFinite(value)) return '';
    const parsed = typeof value === 'number' ? value : parseF32(value);
    return parsed === null ? String(value) : formatDecimalInput(parsed);
}

/** The owning form checks the unrounded candidate, including field ranges and cross-field constraints. */
@Directive({selector: '[decimalValid]'})
export class DecimalValidation {
    readonly decimalValid = input.required<boolean>();
}

/** Text drafts must reach their domain validators before formatting, including partial signs and exponents. */
@Directive({
    selector: 'input[formField][inputmode=decimal],input[formField][decimalField]',
    host: {
        '[value]': 'shown()',
        '[attr.inputmode]': 'decimalField() ? "decimal" : "numeric"',
        '[attr.title]': 'shown() === value() ? null : value()',
        '(input)': 'edit()',
        '(keydown.enter)': 'finish()',
        '(blur)': 'finish(); touch.emit()',
    },
})
export class DecimalField implements FormValueControl<string> {
    readonly value = model.required<string>();
    readonly decimalField = input(true);
    readonly invalid = input(false);
    readonly touch = output<void>();
    private readonly element = inject<ElementRef<HTMLInputElement>>(ElementRef).nativeElement;
    private readonly validation = inject(DecimalValidation, {optional: true});
    // Resets, pastes and selection changes supersede a previous typing session.
    private readonly editing = linkedSignal({source: this.value, computation: () => false});
    protected readonly shown = computed(() => !this.decimalField() || this.editing()
        ? this.value() : display(this.value()));

    protected edit(): void {
        this.value.set(this.element.value);
        this.editing.set(true);
    }

    protected finish(): void {
        if (!this.editing()) return;
        if (this.validation && this.decimalField()) {
            if (this.invalid() || !this.validation.decimalValid()) return;
            const parsed = parseF32(this.value());
            if (parsed !== null) {
                const rounded = roundDecimalInput(parsed);
                if (rounded !== parsed) this.value.set(String(rounded));
            }
        }
        this.editing.set(false);
    }
}

/** Ordinary numeric edits round at the field boundary. Displaying a value never edits its source. */
@Directive({
    selector: 'input[editorDecimal]',
    host: {
        '[value]': 'shown()',
        '[attr.title]': 'editorDecimal()',
        '(input)': 'edit()',
        '(change)': 'commit()',
        '(blur)': 'blur()',
    },
})
export class DecimalInput {
    readonly editorDecimal = input.required<number | string>();
    readonly decimalChange = output<number>();
    readonly decimalInput = output<number>();
    private readonly element = inject<ElementRef<HTMLInputElement>>(ElementRef).nativeElement;
    private readonly draft = signal<string | null>(null);
    protected readonly shown = computed(() => this.draft() ?? display(this.editorDecimal()));

    protected edit(): void {
        this.draft.set(this.element.value);
        const next = parseF32(this.element.value);
        // Live numeric owners use the same invalid sentinel as HTMLInputElement.valueAsNumber.
        this.decimalInput.emit(next === null ? NaN : roundDecimalInput(next));
    }

    protected commit(): void {
        const raw = this.element.value;
        const next = parseF32(raw);
        this.draft.set(null);
        // An input and change can arrive before Angular has propagated the owner's new source.
        this.element.value = next !== null ? formatDecimalInput(next)
            : this.element.type === 'number' ? this.shown() : raw;
        if (next !== null) this.decimalChange.emit(roundDecimalInput(next));
    }

    protected blur(): void {
        if (this.draft() !== null) this.commit();
    }
}
