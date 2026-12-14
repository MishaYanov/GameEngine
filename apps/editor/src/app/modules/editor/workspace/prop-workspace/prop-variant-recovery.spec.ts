import {TestBed} from '@angular/core/testing';
import {By} from '@angular/platform-browser';
import {expect, it, vi} from 'vitest';
import type {VariantRecovery} from '../../../../core/editor/linked-prefabs.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {PropVariantRecovery} from './prop-variant-recovery';

it('emits a targeted discard or the selected typed replacement and resets on the next conflict', () => {
    const review: VariantRecovery = {
        target: {kind: 'component', source_entity: 'owner', component_id: 'old-light'},
        reason: 'Inherited component was removed or replaced',
        choices: [{label: 'New Light', destination: {source_entity: 'owner', component_id: 'new-light'}}],
    };
    const fixture = TestBed.createComponent(PropVariantRecovery);
    fixture.componentRef.setInput('review', review);
    fixture.componentRef.setInput('editable', true);
    const resolved = vi.fn();
    fixture.componentInstance.resolved.subscribe(resolved);
    fixture.detectChanges();

    const root = fixture.nativeElement as HTMLElement;
    const button = (label: string): HTMLButtonElement => Array.from(root.querySelectorAll('button'))
        .find(item => item.textContent.trim() === label)!;
    expect(root.querySelector('[role="alert"]')?.textContent).toContain(review.reason);
    expect(button('Reassign Override').disabled).toBe(true);
    const picker = fixture.debugElement.query(By.directive(EditorSearchPicker)).componentInstance as EditorSearchPicker;
    picker.picked.emit('0');
    fixture.detectChanges();
    button('Reassign Override').click();
    expect(resolved).toHaveBeenLastCalledWith({type: 'resolve_variant_conflict', target: review.target,
        replacement: review.choices[0].destination});

    const next: VariantRecovery = {...review, target: {kind: 'added_child', source_entity: 'local'}, choices: []};
    fixture.componentRef.setInput('review', next);
    fixture.detectChanges();
    expect(button('Reassign Override')).toBeUndefined();
    button('Discard Added Subtree').click();
    expect(resolved).toHaveBeenLastCalledWith({type: 'resolve_variant_conflict', target: next.target, replacement: null});
});
