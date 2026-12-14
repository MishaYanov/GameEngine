import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {framePercentile, graphPath} from './performance-panel';
import {OrthographicViews, panFrame} from './orthographic-views';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}));

describe('Workspace tools', () => {
    it('measures UI frame gaps separately and preserves missing samples', () => {
        expect(framePercentile([])).toBeNull();
        expect(framePercentile([102, 35, ...Array(18).fill(16)])).toBe(35);
    });
    it('keeps missing GPU samples as gaps and bounds the graph to the last minute', () => {
        expect(graphPath([0, 10, null, 5])).toBe('M56,29.00 L57,1.00  M59,15.00');
        expect(graphPath([])).toBe('');
    });

    it('pans in world units and reverses a drag at the same zoom', () => {
        const original = {center: [10, 20] as const, span: 50};
        const moved = panFrame(original, 40, -20, 400);
        expect(moved.center).toEqual([5, 22.5]);
        expect(panFrame(moved, -40, 20, 400)).toEqual(original);
    });

    it('picks against the visible frame and drops an older click from another orthographic tile', async () => {
        const bounds = new DOMRect(0, 0, 300, 200);
        const frame = {center: [0, 0], span: 8};
        const projection = {image: 'data:image/png;base64,AA==', frame, selected: null, bounds_only: 0, limited: false};
        let resolveOlder!: (value: object) => void;
        const older = new Promise<object>(resolve => resolveOlder = resolve);
        const pick = vi.fn().mockReturnValueOnce(older).mockResolvedValueOnce({...projection, selected: 'new-target'});
        vi.mocked(invoke).mockImplementation(async (_operation, args) =>
            (args as {request: {pick: unknown}}).request.pick ? pick() : projection);
        vi.stubGlobal('ResizeObserver', class {
            constructor(private readonly report: (entries: {contentRect: DOMRect}[]) => void) {}
            observe(): void { this.report([{contentRect: bounds}]); }
            disconnect(): void {}
        });
        try {
            TestBed.configureTestingModule({providers: [
                {provide: EditorService, useValue: {workspaceGeneration: signal(1), snapshot: signal({revision: 7, active_scene_id: 'castle'})}},
                {provide: ViewportEditorService, useValue: {state: signal({workspace_generation: 2})}},
            ]});
            const fixture = TestBed.createComponent(OrthographicViews);
            const selected = vi.fn();
            fixture.componentInstance.selected.subscribe(selected);
            await fixture.whenStable();
            const root: HTMLElement = fixture.nativeElement;
            const click = (element: HTMLElement) => {
                Object.defineProperty(element, 'setPointerCapture', {configurable: true, value: vi.fn()});
                vi.spyOn(element, 'getBoundingClientRect').mockReturnValue(bounds);
                for (const type of ['pointerdown', 'pointerup']) {
                    element.dispatchEvent(new PointerEvent(type, {pointerId: 1, clientX: 100, clientY: 100}));
                }
            };
            await vi.waitFor(() => {
                fixture.detectChanges();
                expect(root.querySelectorAll('img')).toHaveLength(3);
            });
            const [top, front] = root.querySelectorAll<HTMLElement>('[tabindex="0"]');
            const zoom = root.querySelector<HTMLButtonElement>('[aria-label="Zoom in top"]')!;
            zoom.click();
            click(top);
            expect(pick).not.toHaveBeenCalled();
            await vi.waitFor(() => expect(invoke).toHaveBeenCalledWith('editor_orthographic_view', {
                request: expect.objectContaining({axis: 'top', frame: {...frame, span: 8 / 1.5}, pick: null}),
            }));
            click(top);
            click(front);
            await vi.waitFor(() => expect(selected).toHaveBeenCalledExactlyOnceWith('new-target'));
            resolveOlder({...projection, selected: 'old-target'});
            await fixture.whenStable();
            expect(pick).toHaveBeenCalledTimes(2);
            expect(selected).toHaveBeenCalledExactlyOnceWith('new-target');
        } finally {
            vi.unstubAllGlobals();
        }
    });
});
