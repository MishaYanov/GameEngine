import {DecimalField} from '../../../../shared/decimal-input';
import {Component, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {probeAxes, type ProbeGridDraft} from './probe-grid-draft';

@Component({
    selector: 'editor-probe-grid-fields',
    imports: [DecimalField, FormField],
    template: `
        @let form = fields();
        <fieldset>
            <legend>Probe grid bounds in world metres</legend>
            <div class="coordinates">
                @for (axis of axes; track axis) {
                    <label>Minimum {{ axis.toUpperCase() }} <input inputmode="decimal" [formField]="form.min[axis]"/></label>
                    <label>Maximum {{ axis.toUpperCase() }} <input inputmode="decimal" [formField]="form.max[axis]"/></label>
                }
            </div>
        </fieldset>
        <fieldset>
            <legend>Samples per axis</legend>
            <div class="coordinates sample-counts">
                @for (axis of axes; track axis) {
                    <label>Samples {{ axis.toUpperCase() }} <input inputmode="numeric" [formField]="form.samples[axis]"/></label>
                }
            </div>
        </fieldset>
    `,
    styles: [`
        :host, .coordinates {display: grid; gap: var(--space-2)}
        .coordinates {grid-template-columns: repeat(2, minmax(0, 1fr))}
        .sample-counts {grid-template-columns: repeat(3, minmax(0, 1fr))}
        fieldset {min-width: 0; margin: 0}
        label {display: grid; gap: var(--space-1)}
        input {box-sizing: border-box; width: 100%; min-width: 0}
    `],
})
export class ProbeGridFields {
    readonly fields = input.required<FieldTree<ProbeGridDraft>>();
    protected readonly axes = probeAxes;
}
