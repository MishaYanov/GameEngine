import {TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {defaultDraft, type BuilderDraft} from './game-builder.models';
import {StepFields} from './step-fields';

it('shows spawn coordinates to hundredths without reauthoring the other axes', async () => {
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {}}]});
    const fixture = TestBed.createComponent(StepFields);
    let draft: BuilderDraft = {...defaultDraft(), spawn: [2.3000002, -10.45678, 0]};
    const changes: Partial<BuilderDraft>[] = [];
    fixture.componentRef.setInput('draft', draft);
    fixture.componentRef.setInput('step', 'spawn');
    fixture.componentInstance.changed.subscribe(value => {
        changes.push(value);
        draft = {...draft, ...value};
        fixture.componentRef.setInput('draft', draft);
    });
    await fixture.whenStable();

    const root: HTMLElement = fixture.nativeElement;
    const axes = Array.from(root.querySelectorAll<HTMLInputElement>('.axes input'));
    expect(axes.map(axis => axis.value)).toEqual(['2.30', '-10.46', '0.00']);
    const x = axes[0];
    x.focus();
    x.blur();
    expect(changes).toEqual([]);
    x.value = '-3.45678';
    x.dispatchEvent(new Event('input'));
    await fixture.whenStable();
    expect(x.value).toBe('-3.45678');
    expect(changes).toEqual([]);
    x.dispatchEvent(new Event('change'));
    await fixture.whenStable();
    expect(changes).toEqual([{spawn: [-3.46, -10.45678, 0]}]);
    expect(x.value).toBe('-3.46');
    for (const value of ['', '-3.459']) {
        x.value = value;
        x.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(x.value).toBe('-3.46');
    }
});
