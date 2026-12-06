import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import axe from 'axe-core';
import type {WorldRegion} from '../../../../core/editor/scene-flow.models';
import {WorldMap} from './world-map';

const regions: readonly WorldRegion[] = Array.from({length: 36}, (_, index) => {
    const [column, row] = [index % 6, Math.floor(index / 6)];
    const x = -1500 + column * 500;
    const z = -1500 + row * 500;
    return {
        world: 'greatwood', scene: `cell-${String.fromCharCode(97 + row)}0${column + 1}`,
        bounds: {min: [x, -8, z], max: [x + 500, 55, z + 500]},
        preload_distance: 110, release_distance: 185,
    };
});

describe('WorldMap', () => {
    let fixture: ComponentFixture<WorldMap>;
    let root: HTMLElement;

    const revision = signal(1);
    const previewTrail = vi.fn();
    const saveTrail = vi.fn();
    const button = (name: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
        .find(candidate => candidate.textContent?.trim() === name)!;

    beforeEach(async () => {
        revision.set(1);
        previewTrail.mockReset();
        saveTrail.mockReset();
        await TestBed.configureTestingModule({
            imports: [WorldMap],
            providers: [{
                provide: EditorService, useValue: {
                    snapshot: () => ({revision: revision()}), workspaceGeneration: () => 2,
                    listWorldTrails: async () => [], previewWorldTrail: previewTrail, applyWorldTrail: saveTrail,
                }
            }],
        }).compileComponents();
        fixture = TestBed.createComponent(WorldMap);
        root = fixture.nativeElement;
        fixture.componentRef.setInput('regions', regions);
        fixture.componentRef.setInput('activeSceneId', 'greatwood');
        fixture.componentRef.setInput('openAvailable', true);
        fixture.componentRef.setInput('playFromHereAvailable', true);
        await fixture.whenStable();
    });

    it('lays out Greatwood north to south with a keyboard-accessible cell list', async () => {
        const cells = root.querySelectorAll<HTMLButtonElement>('.map-cell');
        expect(cells).toHaveLength(36);
        expect(cells[0].dataset['cell']).toBe('cell-a01');
        expect(cells[0].style.top).toBe('0%');
        expect(cells[35].style.top).toBe('83.33333333333333%');
        expect(cells[35].style.left).toBe('83.33333333333333%');
        expect(root.querySelectorAll('.list-cell')).toHaveLength(36);
        expect(root.querySelectorAll('.list-cell[tabindex="-1"]')).toHaveLength(0);
        const accessible = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(accessible.violations).toEqual([]);
    });

    it('selects without opening, opens on double-click, and sends the selected cell center to Play', async () => {
        const map = fixture.componentInstance;
        const open = vi.fn();
        const play = vi.fn();
        map.openCellRequested.subscribe(open);
        map.playFromHereRequested.subscribe(play);
        const cell = root.querySelector<HTMLButtonElement>('.list-cell[data-cell="cell-f03"]')!;
        expect(button('Open Selected Cell').disabled).toBe(true);
        cell.click();
        await fixture.whenStable();
        expect(open).not.toHaveBeenCalled();
        button('Play From Here').click();
        expect(play).toHaveBeenCalledExactlyOnceWith({worldId: 'greatwood', position: [-250, 0, 1250]});
        cell.dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
        expect(open).toHaveBeenCalledExactlyOnceWith('cell-f03');
    });

    it('reports the current region failure, load duration and scoped retry', async () => {
        const retry = vi.fn();
        fixture.componentInstance.retryRegionRequested.subscribe(retry);
        fixture.componentRef.setInput('playing', true);
        fixture.componentRef.setInput('streaming', {
            run_id: 'play-current', waiting_at: 'cell-f03', events: [
                {scene_id: 'cell-e03', phase: 'loading', elapsed_ms: 10},
                {scene_id: 'cell-e03', phase: 'loaded', elapsed_ms: 55},
                {scene_id: 'cell-f03', phase: 'loading', elapsed_ms: 58},
                {scene_id: 'cell-f03', phase: 'failed', elapsed_ms: 65, error: 'Missing data'},
            ]
        });
        await fixture.whenStable();
        expect(root.textContent).toContain('Waiting at the cell-f03 boundary');
        expect(root.textContent).toContain('Loaded in 45 ms');
        expect(root.querySelector('.map-cell[data-cell="cell-f03"]')?.getAttribute('data-state')).toBe('Failed');
        button('Retry cell-f03').click();
        expect(retry).toHaveBeenCalledExactlyOnceWith({run_id: 'play-current', scene_id: 'cell-f03'});
    });

    it('shows native CPU/GPU residency and automatic reevaluation for a cell blocked by a budget', async () => {
        const retry = vi.fn();
        fixture.componentInstance.retryRegionRequested.subscribe(retry);
        fixture.componentRef.setInput('playing', true);
        fixture.componentRef.setInput('streamAssetBytes', 1_048_576);
        fixture.componentRef.setInput('streaming', {
            run_id: 'play-current', waiting_at: 'cell-f03', events: [
                {scene_id: 'cell-e03', phase: 'failed', elapsed_ms: 14, error: 'Missing cell scene'},
            ],
            residency_usage: {resident_cells: 2, retained_cpu_bytes: 8192, live_gpu_bytes: 2_097_152},
            baseline_budget: {kind: 'cpu_bytes', required: 8192, limit: 4096},
            budget_block: {scene_id: 'cell-f03', budget: {kind: 'gpu_bytes', required: 3_145_728, limit: 2_097_152}},
        });
        await fixture.whenStable();
        expect(root.textContent).toContain('2 loaded');
        expect(root.textContent).toContain('8,192 bytes retained CPU source');
        expect(root.textContent).toContain('2.00 MiB logical GPU assets');
        expect(root.textContent).toContain('Persistent world exceeds its Retained CPU source budget');
        expect(root.textContent).not.toContain('1.0 MiB scene assets');
        expect(root.textContent).toContain('Logical GPU assets budget');
        expect(root.textContent).toContain('needs 3.00 MiB · limit 2.00 MiB');
        expect(root.textContent).toContain('checks again as residency changes');
        expect(button('Retry cell-f03')).toBeUndefined();
        button('Retry cell-e03').click();
        expect(retry).toHaveBeenCalledExactlyOnceWith({run_id: 'play-current', scene_id: 'cell-e03'});
    });

    it('adds world coordinates from map clicks and expires the trail review on revision change', async () => {
        const points = [[-1250, 0, -1250], [-750, 0, -1250]];
        previewTrail.mockResolvedValue({preview: {points, length_metres: 500, foliage_in_clearance: 3}});
        fixture.componentRef.setInput('authoringAvailable', true);
        await fixture.whenStable();
        button('Edit Trails').click();
        await fixture.whenStable();
        button('Place on Map').click();
        for (const id of ['cell-a01', 'cell-a02']) {
            const cell = root.querySelector<HTMLButtonElement>('.map-cell[data-cell="' + id + '"]')!;
            vi.spyOn(cell, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 100, 100));
            cell.dispatchEvent(new MouseEvent('click', {detail: 1, clientX: 50, clientY: 50, bubbles: true}));
        }
        await fixture.whenStable();
        expect(root.querySelectorAll('.trail-point')).toHaveLength(2);
        button('Preview Trail').click();
        await fixture.whenStable();
        expect(previewTrail).toHaveBeenCalledWith(expect.objectContaining({world_id: 'greatwood', points}));
        expect(root.querySelector('.trail-line.reviewed')).not.toBeNull();
        expect(button('Save Trail').disabled).toBe(false);
        revision.set(2);
        await fixture.whenStable();
        expect(button('Save Trail').disabled).toBe(true);
        expect(saveTrail).not.toHaveBeenCalled();
    });

    it('shows the runtime position and residency while leaving Edit controls unavailable', async () => {
        const open = vi.fn();
        fixture.componentInstance.openCellRequested.subscribe(open);
        fixture.componentRef.setInput('playing', true);
        fixture.componentRef.setInput('liveWorldId', 'greatwood');
        fixture.componentRef.setInput('focusPosition', [-90, 0.9, 1015]);
        fixture.componentRef.setInput('residentRegions', ['cell-f03', 'cell-e03']);
        await fixture.whenStable();
        expect(root.querySelector('.player-marker')).not.toBeNull();
        const cell = root.querySelector<HTMLButtonElement>('.map-cell[data-cell="cell-f03"]')!;
        expect(cell.dataset['state']).toBe('Loaded');
        cell.dispatchEvent(new MouseEvent('dblclick', {bubbles: true}));
        expect(open).not.toHaveBeenCalled();
        expect(button('Open Selected Cell').disabled).toBe(true);
    });
});
