import {Component, computed, input, linkedSignal, output} from '@angular/core';
import type {PropDraftEdit, VariantRecovery} from '../../../../core/editor/linked-prefabs.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';

@Component({
    selector: 'editor-prop-variant-recovery',
    imports: [EditorSearchPicker],
    template: `
        <section aria-label="Variant conflict recovery">
            <h3>Resolve variant override</h3>
            <p role="alert">{{ review().reason }}</p>
            <p>Recover this edit before saving the variant.</p>
            @if (options().length) {
                <editor-search-picker label="Replacement target" placeholder="Find a compatible target…"
                                      [options]="options()" [value]="choice()" [resultLimit]="100"
                                      [disabled]="!editable()" (picked)="choice.set($event)"/>
                <button type="button" [disabled]="!editable() || !choice()" (click)="reassign()">Reassign Override</button>
            }
            <button type="button" [disabled]="!editable()" (click)="discard()">
                {{ review().target.kind === 'added_child' ? 'Discard Added Subtree' : 'Discard This Override' }}
            </button>
        </section>
    `,
})
export class PropVariantRecovery {
    readonly review = input.required<VariantRecovery>();
    readonly editable = input.required<boolean>();
    readonly resolved = output<Extract<PropDraftEdit, {type: 'resolve_variant_conflict'}>>();
    protected readonly choice = linkedSignal({source: this.review, computation: (): string | null => null});
    protected readonly options = computed(() => this.review().choices.map(({label}, index) => ({id: String(index), label})));

    protected reassign(): void {
        const choice = this.choice();
        if (choice === null || !this.editable()) return;
        const candidate = this.review().choices[Number(choice)];
        if (candidate) this.resolved.emit({type: 'resolve_variant_conflict', target: this.review().target,
            replacement: candidate.destination});
    }

    protected discard(): void {
        if (this.editable()) this.resolved.emit({type: 'resolve_variant_conflict', target: this.review().target, replacement: null});
    }
}
