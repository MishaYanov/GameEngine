import {Component, computed, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {skyColorChannels, type SkyColorDraft} from '../components/sky-component-draft';

// The native color dialog edits sRGB bytes. Numeric edits stay in linear space
// and keep their full precision until the user explicitly picks a swatch.
function byte(linear: string): string {
    const value = Math.min(1, Math.max(0, Number(linear) || 0));
    const srgb = value <= 0.0031308 ? 12.92 * value : 1.055 * value ** (1 / 2.4) - 0.055;
    return Math.round(srgb * 255).toString(16).padStart(2, '0');
}

function linear(hex: string): string {
    const srgb = Number.parseInt(hex, 16) / 255;
    return String(Number((srgb <= 0.04045 ? srgb / 12.92 : ((srgb + 0.055) / 1.055) ** 2.4).toFixed(7)));
}

@Component({
    selector: 'editor-linear-color-field',
    imports: [FormField],
    template: `
        <div class="channels" role="group" [attr.aria-label]="label() + ' (linear RGB)'">
            <label class="swatch">Color
                <input #picker type="color" [attr.aria-label]="label() + ' color picker (sRGB)'"
                       [value]="preview()" (input)="choose(picker.value)"/>
            </label>
            @for (channel of channels; track channel.key) {
                <label>{{ label() }} {{ channel.label.toLowerCase() }}
                    <input inputmode="decimal" [formField]="fields()[channel.key]"/>
                </label>
            }
        </div>
    `,
    styles: `
        :host {display: block; min-width: 0; container-type: inline-size}
        .channels {display: grid; grid-template-columns: 3.25rem repeat(3, minmax(0, 1fr)); gap: var(--space-2)}
        label {display: grid; gap: var(--space-1); align-content: end; color: var(--color-text-secondary); min-width: 0}
        input {width: 100%; min-width: 0; height: var(--layout-control-height)}
        @container (max-width: 21rem) {
            .channels {grid-template-columns: repeat(2, minmax(0, 1fr))}
        }
    `,
})
export class LinearColorField {
    readonly label = input.required<string>();
    readonly fields = input.required<FieldTree<SkyColorDraft>>();
    protected readonly channels = skyColorChannels;
    protected readonly preview = computed(() => '#' + this.channels.map(({key}) => byte(this.fields()[key]().value())).join(''));

    protected choose(hex: string): void {
        if (!/^#[\da-f]{6}$/i.test(hex)) return;
        this.fields()().value.set({
            red: linear(hex.slice(1, 3)),
            green: linear(hex.slice(3, 5)),
            blue: linear(hex.slice(5, 7)),
        });
        this.fields()().markAsDirty();
    }
}
