import {DecimalField} from '../../../../shared/decimal-input';
import {Component, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {LinearColorField} from './linear-color-field';
import type {VolumetricFogDraft} from './volumetric-fog-draft';

@Component({
    selector: 'editor-volumetric-fog-fields',
    imports: [DecimalField, FormField, LinearColorField],
    templateUrl: './volumetric-fog-fields.html',
    styles: [`
        :host {display: grid; gap: var(--space-2)}
        .fog-fields {display: grid; grid-template-columns: repeat(auto-fit, minmax(min(8rem, 100%), 1fr)); gap: var(--space-2)}
        label {display: grid; gap: var(--space-1)}
        input, select {box-sizing: border-box; width: 100%; min-width: 0}
    `],
})
export class VolumetricFogFields {
    readonly fields = input.required<FieldTree<VolumetricFogDraft>>();
    protected readonly numbers = [
        {field: 'density', label: 'Density (per metre)'},
        {field: 'heightFalloff', label: 'Height falloff (per metre)'},
        {field: 'baseHeight', label: 'Base height (m)'},
        {field: 'startDistance', label: 'Start distance (m)'},
        {field: 'endDistance', label: 'End distance (m)'},
        {field: 'scatteringIntensity', label: 'Scattering intensity'},
        {field: 'phaseAnisotropy', label: 'Phase anisotropy'},
    ] as const;
}
