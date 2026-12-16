import {Component, computed, input, output} from '@angular/core';
import {validEnvironmentScale} from '../../../../core/editor/environment-time.models';

@Component({
    selector: 'editor-environment-speed',
    template: `
        <label>Environment speed (0–1)
            <input #speed type="number" inputmode="decimal" min="0" max="1" step="0.001"
                   [value]="factor()" [attr.aria-invalid]="invalid() ? 'true' : null"
                   (input)="change(speed.valueAsNumber)">
        </label>
        <p>0 pauses environment effects. 1 restores normal speed. Gameplay keeps running.</p>
    `,
    styles: `
        :host, label { display: grid; gap: var(--space-1); min-width: 0; }
        p { margin: 0; color: var(--color-text-secondary); }
        input {
            min-width: 0;
            min-height: var(--layout-control-height);
            padding: var(--space-1) var(--space-2);
            border: var(--border-width) solid var(--color-border-strong);
            border-radius: var(--radius-sm);
            background: var(--color-control);
            color: var(--color-text);
            font: inherit;
        }
    `,
})
export class EnvironmentSpeedField {
    readonly scaleMilli = input.required<number>();
    readonly scaleMilliChanged = output<number>();
    protected readonly invalid = computed(() => !validEnvironmentScale(this.scaleMilli()));
    protected readonly factor = computed(() => Number.isFinite(this.scaleMilli()) ? this.scaleMilli() / 1000 : '');

    protected change(factor: number): void {
        const milli = Math.round(factor * 1000);
        // A fourth decimal must remain invalid instead of silently changing the chosen speed.
        this.scaleMilliChanged.emit(milli / 1000 === factor ? milli : factor * 1000);
    }
}
