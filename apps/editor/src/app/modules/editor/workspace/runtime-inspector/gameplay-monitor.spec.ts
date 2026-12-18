import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import {readGameplayInspection} from '../../../../core/editor/gameplay-inspection';
import {GameplayMonitor} from './gameplay-monitor';

const data = {active: true, run_id: 'first', values: {coins: -4}, reload_state: 'applied', reload_count: 2, reload_error: null};

it('rejects malformed, oversized and fractional gameplay values', () => {
    expect(readGameplayInspection(data)).toEqual(data);
    for (const values of [{'bad key': 1}, {a: 0.5}, {a: 2147483648}, new Array(129).fill(1),
        Object.fromEntries(Array.from({length: 129}, (_, i) => [i, i]))]) {
        expect(() => readGameplayInspection({...data, values})).toThrow();
    }
});

it('shows committed values and clears the old run on restart', async () => {
    const inspectGameplay = vi.fn().mockResolvedValue(data);
    const pending = signal(0);
    const authoringScope = vi.fn(async () => {
        // The actual command queue reads this signal while accepting a request.
        pending();
        return {};
    });
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        workspaceGeneration: signal(4), authoringScope, inspectGameplay,
    }}]});
    const fixture = TestBed.createComponent(GameplayMonitor);
    fixture.componentRef.setInput('runId', 'first');
    await fixture.whenStable();
    const root = fixture.nativeElement as HTMLElement;
    await vi.waitFor(() => expect(root.textContent).toContain('coins'));
    expect(root.textContent).toContain('-4');
    pending.set(1);
    await fixture.whenStable();
    expect(authoringScope).toHaveBeenCalledTimes(1);
    fixture.componentRef.setInput('runId', 'second');
    await fixture.whenStable();
    expect(root.textContent).not.toContain('coins');
    fixture.destroy();
});
