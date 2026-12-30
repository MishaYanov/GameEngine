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
    const sample = {...data, variables: {open: 'Saved · Flag(true)'}, budget: [100, 400], time_scale: 0.25,
        ray: {origin: [0, 1, 0], end: [0, 1, -3], distance: 3, normal: [0, 0, 1], entity: 'wall'},
        overlays: [{name: 'inventory', priority: 7}], controls_captured: true, runtime: {casting: 1}, recent_events: [{name: 'impact', position: [0, 1, 2], value: 7}]};
    expect(() => readGameplayInspection({...sample, recent_events: [{...sample.recent_events[0], position: [1]}]})).toThrow();
    const inspectGameplay = vi.fn().mockResolvedValue(readGameplayInspection(sample));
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
    expect(root.textContent).toContain('casting');
    expect(root.textContent).toContain('wall · 3.00 m');
    expect(root.textContent).toContain('inventory · priority 7');
    expect(() => readGameplayInspection({...sample, ray: {...sample.ray, end: []}})).toThrow();
    expect(root.textContent).toContain('25.0%');
    expect(root.textContent).toContain('Overlay controls');
    expect(root.textContent).toContain('Saved · Flag(true)');
    expect(() => readGameplayInspection({...sample, budget: [401, 400]})).toThrow();
    expect(root.textContent).toContain('impact (0, 1, 2)');
    pending.set(1);
    await fixture.whenStable();
    expect(authoringScope).toHaveBeenCalledTimes(1);
    fixture.componentRef.setInput('runId', 'second');
    await fixture.whenStable();
    expect(root.textContent).not.toContain('coins');
    fixture.destroy();
});
