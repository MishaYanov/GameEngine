import '@angular/compiler';
import {Injector, runInInjectionContext} from '@angular/core';
import {describe, expect, it, vi} from 'vitest';
import {AdminApi} from './api';
import {ResourceMetrics} from './metrics';
import {bytes, deviceState, sampleMetrics} from './metrics.models';

describe('Resource metrics presentation', () => {
    it('keeps missing GPU timing distinct from zero and classifies stale and closed sessions', () => {
        expect(deviceState({closed: false, updated_ms: 1000}, 2000)).toBe('LIVE');
        expect(deviceState({closed: false, updated_ms: 1000}, 7000)).toBe('STALE');
        expect(deviceState({closed: true, updated_ms: 1000}, 2000)).toBe('CLOSED');
        expect(bytes(0)).toBe('0 B');
        expect(bytes(1024 * 1024)).toBe('1.00 MiB');
    });
    it('keeps presentation images outside exact allocated-byte totals in preview', () => {
        const snapshot = sampleMetrics().selected!;
        expect(snapshot.resources.reduce((sum, row) => sum + row.allocation_bytes, 0)).toBe(snapshot.totals.allocation_bytes);
        expect(snapshot.resources.find(row => row.kind === 'swapchain_image')?.memory_type).toBeNull();
        expect(snapshot.totals.allocation_bytes).toBeGreaterThan(snapshot.totals.payload_bytes);
    });
});

describe('Resource metrics device selection', () => {
    it('follows a live session appearing after a closed session', async () => {
        const first = sampleMetrics();
        first.devices[0]!.closed = true;
        first.selected!.closed = true;
        const second = sampleMetrics();
        second.devices[0]!.session_id = 'game-live';
        second.devices[0]!.id = 'game-live:1';
        second.selected!.session_id = 'game-live';
        const call = vi.fn().mockResolvedValueOnce(first).mockResolvedValueOnce(second);
        const injector = Injector.create({providers: [{provide: AdminApi, useValue: {call}}]});
        try {
            const view = runInInjectionContext(injector, () => new ResourceMetrics());
            await Promise.resolve();
            expect(view.status()).toBe('CLOSED');
            await view.refresh();
            expect(call).toHaveBeenLastCalledWith('resource_metrics', {selectedId: null});
            expect(view.status()).toBe('LIVE');
            expect(view.snapshot()?.session_id).toBe('game-live');

            call.mockResolvedValueOnce(first);
            const select = document.createElement('select');
            select.add(new Option('Previous session', 'game-preview:1'));
            select.addEventListener('change', event => view.selectDevice(event));
            select.dispatchEvent(new Event('change'));
            await Promise.resolve();
            expect(call).toHaveBeenLastCalledWith('resource_metrics', {selectedId: 'game-preview:1'});
            expect(view.status()).toBe('CLOSED');
        } finally {
            injector.destroy();
        }
    });
});
