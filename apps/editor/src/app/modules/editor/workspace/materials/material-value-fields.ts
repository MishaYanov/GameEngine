import {Component, computed, input, output} from '@angular/core';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {linearColorFromHex, linearColorToHex} from '../scene-actions/linear-color-field';
import {surfacePreset, type ParameterDraft} from './material-draft';
import {materialFloat} from '../../../../core/editor/material-float.models';

@Component({
    selector: 'editor-material-value-fields',
    imports: [EditorSearchPicker],
    styleUrl: './material-fields.scss',
    template: `
        @let row = parameter();
        @if (channel(); as scalar) {
            <p>{{ scalar.label }} · 0–{{ scalar.max }} · Default {{ scalar.neutral }}</p>
            @if (scalar.name === 'displacement') {
                <p>Vertical movement in world units. The collider stays in place.</p>
            }
        }
        @if (preset(); as surface) { <p>{{ surface.hint }}</p> }
        @switch (row.type) {
            @case ('boolean') {
                <label class="check">
                    <input #flag type="checkbox" [disabled]="disabled()" [checked]="row.values[0] === 'true'"
                        (change)="set(0, flag.checked ? 'true' : 'false')"/>{{ row.name }}
                </label>
            }
            @case ('texture') {
                <editor-search-picker [label]="row.name + ' texture'" placeholder="Choose a project texture…"
                    [value]="row.values[0] || null" [options]="textures()" [disabled]="disabled()"
                    [resultLimit]="80" (picked)="set(0, $event)"/>
            }
            @default {
                <div class="values">
                    @if (row.type === 'color') {
                        <label class="swatch">Color
                            <input #swatch type="color" [attr.aria-label]="row.name + ' sRGB color picker'"
                                [disabled]="disabled()" [value]="preview()" (input)="pick(swatch.value)"/>
                        </label>
                    }
                    @for (label of labels(); track $index; let i = $index) {
                        <label>{{ label }}
                            <input #part inputmode="decimal" [value]="row.values[i]" [disabled]="disabled()"
                                [attr.aria-label]="row.name + ' ' + label" (input)="set(i, part.value)"/>
                        </label>
                    }
                </div>
            }
        }
    `,
})
export class MaterialValueFields {
    readonly parameter = input.required<ParameterDraft>();
    readonly disabled = input(false);
    readonly textures = input.required<readonly SearchPickerOption[]>();
    readonly changed = output<ParameterDraft>();
    protected readonly preset = computed(() => surfacePreset(this.parameter()));
    protected readonly channel = computed(() => materialFloat(this.parameter().name));
    protected readonly labels = computed(() => {
        const preset = this.preset();
        if (preset) return preset.fields;
        const {type, values} = this.parameter();
        if (type === 'color') return ['R', 'G', 'B', 'A'];
        return values.length === 1 ? ['Value'] : ['X', 'Y', 'Z', 'W'].slice(0, values.length);
    });
    protected readonly preview = computed(() => {
        const [red, green, blue] = this.parameter().values;
        return linearColorToHex(Number(red), Number(green), Number(blue));
    });

    protected set(index: number, value: string): void {
        if (this.disabled()) return;
        const row = this.parameter();
        this.changed.emit({...row, values: row.values.map((prior, i) => index === i ? value : prior)});
    }

    protected pick(hex: string): void {
        const rgb = linearColorFromHex(hex);
        if (this.disabled() || !rgb) return;
        const row = this.parameter();
        this.changed.emit({...row, values: [...rgb.map(String), row.values[3]]});
    }
}
