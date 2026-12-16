import {DecimalField} from '../../../../shared/decimal-input';
import {Component, input} from '@angular/core';
import {type FieldTree, FormField} from '@angular/forms/signals';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import type {PbrMaterialDraft} from './pbr-material-draft';

@Component({
    selector: 'editor-pbr-material-fields',
    imports: [DecimalField, FormField, EditorSearchPicker],
    templateUrl: './pbr-material-fields.html',
    styleUrl: './pbr-material-fields.scss',
})
export class PbrMaterialFields {
    readonly fields = input.required<FieldTree<PbrMaterialDraft>>();
    readonly masks = input.required<readonly SearchPickerOption[]>();
    readonly disabled = input(false);

    protected readonly channels = ['red', 'green', 'blue'] as const;

    protected chooseMask(id: string): void {
        if (!this.disabled() && (!id || this.masks().some(mask => mask.id === id))) {
            this.fields().weathering.mask().value.set(id);
        }
    }
}
