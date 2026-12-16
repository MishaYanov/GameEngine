import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, input, output} from '@angular/core';
import type {Pair} from './world-builder.models';

@Component({
    selector: 'editor-world-range',
    imports: [DecimalInput],
    styleUrl: './world-controls.scss',
    template: `
        <span class="muted">{{label()}}</span>
        <div class="range">
            <input type="number" [attr.aria-label]="label() + ' minimum'" [min]="min()" [max]="max()" step="any"
                   [editorDecimal]="values()[0]" (decimalChange)="changed.emit([$event, values()[1]])"/>
            <input type="number" [attr.aria-label]="label() + ' maximum'" [min]="min()" [max]="max()" step="any"
                   [editorDecimal]="values()[1]" (decimalChange)="changed.emit([values()[0], $event])"/>
        </div>
    `,
})
export class WorldRange {
    readonly label = input.required<string>();
    readonly values = input.required<Pair>();
    readonly min = input(-100_000);
    readonly max = input(100_000);
    readonly changed = output<Pair>();
}
