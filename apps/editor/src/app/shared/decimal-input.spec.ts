import {Component, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {form, FormField} from '@angular/forms/signals';
import {DecimalField, DecimalInput, DecimalValidation} from './decimal-input';

@Component({
    imports: [FormField, DecimalField, DecimalInput, DecimalValidation],
    template: `
        <input inputmode="decimal" [formField]="fields.distance"/>
        <input inputmode="numeric" [formField]="fields.count"/>
        <input type="number" step="0.01" [editorDecimal]="speed()" (decimalInput)="speed.set($event)"/>
        <fieldset [decimalValid]="withinRange()">
            <input inputmode="decimal" [formField]="fields.strength"/>
        </fieldset>
    `,
})
class DecimalHost {
    readonly draft = signal({distance: '1.23456', count: '10', strength: '0.7635'});
    readonly fields = form(this.draft);
    readonly speed = signal(2.5);
    protected withinRange(): boolean {
        const value = Number(this.draft().strength);
        return value >= 0 && value <= 1;
    }
}

describe('decimal controls', () => {
    it('formats decimal fields without dirtying other signal form drafts or hiding partial input', async () => {
        const fixture = TestBed.createComponent(DecimalHost);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const [distance, count] = root.querySelectorAll('input');
        const {draft, fields} = fixture.componentInstance;
        expect(distance.value).toBe('1.23');
        expect(count.value).toBe('10');
        distance.focus();
        distance.blur();
        expect(draft().distance).toBe('1.23456');
        expect(fields.distance().dirty()).toBe(false);
        expect(fields.distance().touched()).toBe(true);
        distance.focus();
        for (const raw of ['-', '1e-', '1.00001']) {
            distance.value = raw;
            distance.dispatchEvent(new Event('input'));
            await fixture.whenStable();
            expect(distance.value).toBe(raw);
            expect(draft().distance).toBe(raw);
        }
        distance.blur();
        await fixture.whenStable();
        expect(distance.value).toBe('1.00');
        expect(distance.title).toBe('1.00001');
        draft.set({...draft(), distance: '0.5', count: '11'});
        await fixture.whenStable();
        expect(distance.value).toBe('0.50');
        expect(count.value).toBe('11');
    });

    it('only rounds explicitly edited, valid drafts on Enter or blur', async () => {
        const fixture = TestBed.createComponent(DecimalHost);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const strength = root.querySelector<HTMLInputElement>('fieldset input')!;
        const {draft} = fixture.componentInstance;
        strength.focus();
        strength.blur();
        expect(strength.value).toBe('0.76');
        expect(draft().strength).toBe('0.7635');
        for (const [typed, expected, enter] of [['1.001', '1.001', false], ['0.567', '0.57', true],
            ['0.304', '0.3', false]] as const) {
            strength.focus();
            strength.value = typed;
            strength.dispatchEvent(new Event('input'));
            await fixture.whenStable();
            expect(draft().strength).toBe(typed);
            if (enter) strength.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter'}));
            else strength.blur();
            await fixture.whenStable();
            expect(draft().strength).toBe(expected);
            expect(strength.value).toBe(expected === '0.3' ? '0.30' : expected);
        }
    });

    it('rounds live numeric edits without replacing the focused draft', async () => {
        const fixture = TestBed.createComponent(DecimalHost);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const speed = root.querySelector<HTMLInputElement>('input[type="number"]')!;
        expect(speed.value).toBe('2.50');
        speed.focus();
        speed.value = '2.6789';
        speed.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(speed.value).toBe('2.6789');
        expect(fixture.componentInstance.speed()).toBe(2.68);
        speed.blur();
        await fixture.whenStable();
        expect(speed.value).toBe('2.68');
        speed.value = '4.673';
        speed.dispatchEvent(new Event('input'));
        speed.dispatchEvent(new Event('change'));
        expect(speed.value).toBe('4.67');
        await fixture.whenStable();
        expect(speed.value).toBe('4.67');
        expect(fixture.componentInstance.speed()).toBe(4.67);
    });
});
