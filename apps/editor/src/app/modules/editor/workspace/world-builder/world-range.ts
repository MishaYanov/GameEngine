import {Component, input, output} from '@angular/core';
import type {Pair} from './world-builder.models';

@Component({
    selector: 'editor-world-range',
    styleUrl: './world-controls.scss',
    template: `
        <span class="muted">{{label()}}</span>
        <div class="range">
            <input type="number" [attr.aria-label]="label() + ' minimum'" [min]="min()" [max]="max()" step="any"
                   #low [value]="values()[0]" (change)="changed.emit([+low.value, values()[1]])"/>
            <input type="number" [attr.aria-label]="label() + ' maximum'" [min]="min()" [max]="max()" step="any"
                   #high [value]="values()[1]" (change)="changed.emit([values()[0], +high.value])"/>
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
