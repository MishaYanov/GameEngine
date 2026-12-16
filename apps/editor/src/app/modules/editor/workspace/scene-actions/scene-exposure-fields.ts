import {DecimalField} from '../../../../shared/decimal-input';
import {Component, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import type {ExposureDraft} from './exposure-draft';

@Component({
    selector: 'editor-scene-exposure-fields',
    imports: [DecimalField, FormField],
    template: `
        @let exposure = fields();
        @let mode = exposure.mode().value();
        <label>Exposure mode
            <select [formField]="exposure.mode">
                <option value="legacy">Legacy</option>
                <option value="manual">Manual</option>
                <option value="adaptive">Adaptive</option>
            </select>
        </label>
        @if (mode !== 'legacy') {
            <label>Exposure compensation (EV) <input inputmode="decimal" [formField]="exposure.compensationEv"/></label>
        }
        @if (mode === 'adaptive') {
            <div class="paired-fields">
                <label>Minimum exposure (EV) <input inputmode="decimal" [formField]="exposure.minimumEv"/></label>
                <label>Maximum exposure (EV) <input inputmode="decimal" [formField]="exposure.maximumEv"/></label>
                <label>Brightening time (seconds) <input inputmode="decimal" [formField]="exposure.brightenSeconds"/></label>
                <label>Darkening time (seconds) <input inputmode="decimal" [formField]="exposure.darkenSeconds"/></label>
            </div>
        }
    `,
    styles: [`
        :host {display: grid; grid-template-columns: repeat(auto-fit, minmax(min(13rem, 100%), 1fr)); gap: var(--space-2)}
        .paired-fields {grid-column: 1 / -1}
        .paired-fields {display: grid; grid-template-columns: repeat(auto-fit, minmax(min(9rem, 100%), 1fr)); gap: var(--space-2)}
        label {display: grid; gap: var(--space-1); align-content: end; color: var(--color-text-secondary)}
        input, select {box-sizing: border-box; width: 100%; min-width: 0}
    `],
})
export class SceneExposureFields {
    readonly fields = input.required<FieldTree<ExposureDraft>>();
}
