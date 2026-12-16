import {Component, input, model, output, signal} from '@angular/core';
import {formatDecimalInput, roundDecimalInput} from '../../../core/editor/authoring-number';
import {EditorIcon} from '../../icons/editor-icon';
import {numericExpression} from './numeric-expression';

export type Vector3Value = readonly [number, number, number];
export type Vector3Axis = 0 | 1 | 2;

export interface Vector3Change {
    readonly axis: Vector3Axis;
    readonly value: number;
}

interface AxisDrag {
    readonly pointer: number;
    readonly axis: Vector3Axis;
    readonly handle: HTMLElement;
    readonly input: HTMLInputElement;
    x: number;
    value: number;
}

let nextVectorId = 0;

/** Numeric presentation and field gestures; the owner decides how values are applied. */
@Component({
    selector: 'editor-vector3-field',
    imports: [EditorIcon],
    templateUrl: './vector3-field.html',
    styleUrl: './vector3-field.scss',
})
export class Vector3Field {
    readonly label = input.required<string>();
    readonly value = input.required<Vector3Value>();
    readonly unit = input('');
    readonly compactNumbers = input(true);
    readonly disabled = input(false);
    readonly lockable = input(false);
    readonly lockHint = input('');
    readonly displayUnit = input('');
    readonly increment = input(0.01);
    readonly resettable = input(false);
    readonly modified = input(false);
    readonly resetRequested = output<void>();
    readonly locked = model(false);
    readonly valueChanged = output<Vector3Change>();
    readonly editStarted = output<void>();
    readonly editCommitted = output<void>();
    readonly editCancelled = output<void>();

    protected readonly axes: readonly {readonly index: Vector3Axis; readonly name: string}[] = [
        {index: 0, name: 'X'},
        {index: 1, name: 'Y'},
        {index: 2, name: 'Z'},
    ];
    private readonly fieldId = `vector3-${nextVectorId++}`;
    protected readonly labelId = `${this.fieldId}-label`;
    protected readonly errorId = `${this.fieldId}-error`;
    protected readonly lockHintId = `${this.fieldId}-lock-hint`;
    protected readonly focusedAxis = signal<Vector3Axis | null>(null);
    protected readonly activeAxis = signal<Vector3Axis | null>(null);
    protected readonly invalidAxis = signal<Vector3Axis | null>(null);
    protected readonly draft = signal('');
    protected readonly expressionAxis = signal<Vector3Axis | null>(null);
    protected readonly scrubHint = 'Drag the axis to adjust, Shift for precision, Ctrl to snap. Use ↑ or ↓ to step, = for arithmetic, Esc to cancel.';
    private initialValue = '';
    private drag: AxisDrag | null = null;

    protected toggleLock(): void {
        if (this.lockable() && !this.disabled()) this.locked.update(locked => !locked);
    }

    protected displayValue(axis: Vector3Axis): string {
        if (this.activeAxis() === axis) return this.draft();
        return this.restingValue(axis);
    }

    protected preciseValue(axis: Vector3Axis): string {
        return String(this.value()[axis]);
    }

    protected start(input: HTMLInputElement, axis: Vector3Axis): void {
        this.focusedAxis.set(axis);
        if (this.beginAxis(axis)) input.value = this.initialValue;
    }

    protected blur(input: HTMLInputElement, axis: Vector3Axis): void {
        if (this.focusedAxis() === axis) this.focusedAxis.set(null);
        if (this.drag?.axis === axis) this.cancel(input);
        this.finish(input, axis);
    }

    protected keydown(event: KeyboardEvent, input: HTMLInputElement, axis: Vector3Axis): void {
        if (!this.disabled() && !event.isComposing && !event.metaKey && !event.altKey) {
            if (event.key === 'ArrowUp' || event.key === 'ArrowDown') {
                event.preventDefault();
                event.stopPropagation();
                this.beginAxis(axis);
                const direction = event.key === 'ArrowUp' ? 1 : -1;
                const step = this.increment() * (event.shiftKey ? 0.1 : event.ctrlKey ? 10 : 1);
                const value = numericExpression(input.value) ?? this.value()[axis];
                this.setNumber(input, axis, value + direction * step, event.shiftKey);
                return;
            }
            if (input.type === 'number' && (event.key === '=' || event.key === '(' ||
                (input.value !== '' && ['*', '/', ' '].includes(event.key)))) {
                event.preventDefault();
                event.stopPropagation();
                this.expression(input, axis, event.key === '=' ? '' :
                    event.key === '(' ? '(' : input.value + event.key);
                return;
            }
        }
        if (event.key !== 'Enter' && event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key === 'Escape' && this.activeAxis() === axis) {
            this.cancel(input);
        } else if (event.key === 'Enter') {
            this.finish(input, axis);
        }
    }

    protected paste(event: ClipboardEvent, input: HTMLInputElement, axis: Vector3Axis): void {
        const value = event.clipboardData?.getData('text/plain').trim();
        if (this.disabled() || !value || input.type !== 'number' || Number.isFinite(Number(value))) return;
        event.preventDefault();
        this.expression(input, axis, value);
    }

    protected beginDrag(event: PointerEvent, input: HTMLInputElement, axis: Vector3Axis): void {
        if (this.disabled() || this.drag || event.button !== 0 || !event.isPrimary) return;
        event.preventDefault();
        const handle = event.currentTarget as HTMLElement;
        input.focus({preventScroll: true});
        this.beginAxis(axis);
        handle.setPointerCapture(event.pointerId);
        this.drag = {pointer: event.pointerId, axis, handle, input, x: event.clientX, value: this.value()[axis]};
    }

    protected dragMoved(event: PointerEvent): void {
        const drag = this.drag;
        if (!drag || drag.pointer !== event.pointerId || this.disabled() || event.clientX === drag.x) return;
        const step = this.increment();
        drag.value += (event.clientX - drag.x) * step * (event.shiftKey ? 0.1 : 1);
        drag.x = event.clientX;
        const snap = step * 10;
        this.setNumber(drag.input, drag.axis, event.ctrlKey ? Math.round(drag.value / snap) * snap : drag.value,
            event.shiftKey);
    }

    protected endDrag(event: PointerEvent, commit: boolean): void {
        const drag = this.drag;
        if (!drag || drag.pointer !== event.pointerId) return;
        if (commit) {
            this.dragMoved(event);
            this.finish(drag.input, drag.axis);
        } else this.cancel(drag.input);
    }

    private releaseDrag(): void {
        const drag = this.drag;
        this.drag = null;
        if (drag?.handle.hasPointerCapture(drag.pointer)) drag.handle.releasePointerCapture(drag.pointer);
    }

    private cancel(input: HTMLInputElement): void {
        this.releaseDrag();
        this.activeAxis.set(null);
        this.invalidAxis.set(null);
        this.expressionAxis.set(null);
        input.type = 'number';
        input.value = this.initialValue;
        this.editCancelled.emit();
    }

    private expression(input: HTMLInputElement, axis: Vector3Axis, value: string): void {
        this.beginAxis(axis);
        this.expressionAxis.set(axis);
        input.type = 'text';
        input.value = value;
        this.change(input, axis);
    }

    private setNumber(input: HTMLInputElement, axis: Vector3Axis, value: number, precise: boolean): void {
        if (!Number.isFinite(value)) return;
        this.expressionAxis.set(null);
        input.type = 'number';
        input.value = precise || !this.compactNumbers() ? String(Number(value.toPrecision(14))) : formatDecimalInput(value);
        this.change(input, axis, precise);
    }

    private restingValue(axis: Vector3Axis): string {
        return this.compactNumbers() ? formatDecimalInput(this.value()[axis]) : this.preciseValue(axis);
    }

    protected change(input: HTMLInputElement, axis: Vector3Axis, precise = false): void {
        if (this.disabled()) return;
        this.beginAxis(axis);
        this.draft.set(input.value);
        const value = numericExpression(input.value);
        if (value === null) {
            this.invalidAxis.set(axis);
            return;
        }
        this.invalidAxis.set(null);
        this.valueChanged.emit({axis, value: precise || !this.compactNumbers() ? value : roundDecimalInput(value)});
    }

    protected finish(input: HTMLInputElement, axis: Vector3Axis): void {
        if (this.activeAxis() !== axis) return;
        if (this.expressionAxis() === axis && this.invalidAxis() === axis) {
            this.cancel(input);
            return;
        }
        this.releaseDrag();
        this.expressionAxis.set(null);
        input.type = 'number';
        this.activeAxis.set(null);
        this.invalidAxis.set(null);
        // An invalid intermediate entry was never emitted. Restore the last valid value.
        input.value = this.restingValue(axis);
        this.editCommitted.emit();
    }

    private beginAxis(axis: Vector3Axis): boolean {
        if (this.disabled() || this.activeAxis() === axis) return false;
        this.initialValue = this.restingValue(axis);
        this.activeAxis.set(axis);
        this.draft.set(this.initialValue);
        this.invalidAxis.set(null);
        this.editStarted.emit();
        return true;
    }
}
