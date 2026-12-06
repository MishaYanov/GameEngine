import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {ProblemsPanel} from './problems-panel';

describe('Scene diagnostics', () => {
    const dialog = HTMLDialogElement.prototype;
    const originalShow = Object.getOwnPropertyDescriptor(dialog, 'showModal');
    const originalClose = Object.getOwnPropertyDescriptor(dialog, 'close');
    beforeAll(() => {
        Object.defineProperty(dialog, 'showModal', {
            configurable: true,
            value(this: HTMLDialogElement) { this.setAttribute('open', ''); },
        });
        Object.defineProperty(dialog, 'close', {
            configurable: true,
            value(this: HTMLDialogElement) { this.removeAttribute('open'); },
        });
    });
    afterAll(() => {
        if (originalShow) Object.defineProperty(dialog, 'showModal', originalShow);
        else Reflect.deleteProperty(dialog, 'showModal');
        if (originalClose) Object.defineProperty(dialog, 'close', originalClose);
        else Reflect.deleteProperty(dialog, 'close');
    });

    async function setup() {
        const snapshot = signal({mode: 'edit', scene_revision: 7, active_scene_id: 'castle'});
        const state = signal({workspace_generation: 3, isolated_roots: [] as string[]});
        const scanScene = vi.fn().mockResolvedValue({
            generation: 3, scene_revision: 7, meshes: 43, limited: false,
            findings: Array.from({length: 43}, (_, index) => ({
                key: 'stone-' + index, group: 'Possible floating', detail: 'Gap below the bounds.',
            })),
        });
        TestBed.configureTestingModule({providers: [
            {provide: EditorService, useValue: {
                snapshot, scanScene, assetCatalogVersion: signal(0), nativeAvailable: false,
                document: () => ({entities: [{key: 'stone-42', name: 'North tower'}]}),
            }},
            {provide: ViewportEditorService, useValue: {state}},
        ]});
        const fixture = TestBed.createComponent(ProblemsPanel);
        fixture.componentRef.setInput('available', true);
        fixture.componentRef.setInput('open', true);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const button = (label: string) => [...root.querySelectorAll('button')].find(b => b.textContent.trim() === label)!;
        button('Scan scene').click();
        await fixture.whenStable();
        return {fixture, root, button, snapshot, state, scanScene};
    }

    it('pages the review, searches by display name and expires it when geometry changes', async () => {
        const {fixture, root, button, snapshot, scanScene} = await setup();
        expect(scanScene).toHaveBeenCalledWith(3, 7);
        expect(root.querySelectorAll('li button')).toHaveLength(40);
        button('Next').click();
        await fixture.whenStable();
        expect(root.querySelectorAll('li button')).toHaveLength(3);
        const query = root.querySelector<HTMLInputElement>('input[type=search]')!;
        query.value = 'north';
        query.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(root.querySelectorAll('li button')).toHaveLength(1);
        snapshot.update(s => ({...s, scene_revision: 8}));
        await fixture.whenStable();
        expect(root.querySelectorAll('li button')).toHaveLength(0);
        expect(root.textContent).toContain('Scan again');
    });

    it('retires geometry results when isolation changes', async () => {
        const {fixture, root, state} = await setup();
        state.update(s => ({...s, isolated_roots: ['tower']}));
        await fixture.whenStable();
        expect(root.textContent).toContain('Scan again');
    });

    it('clears a retired scan and does not publish its failure or clear the newer scan', async () => {
        const {fixture, root, button, snapshot, scanScene} = await setup();
        let rejectOld!: (error: Error) => void;
        const old = new Promise<never>((_, reject) => rejectOld = reject);
        let finishLatest!: () => void;
        const latest = new Promise(resolve => {
            finishLatest = () => resolve({generation: 3, scene_revision: 8, meshes: 2, limited: false, findings: []});
        });
        scanScene.mockReturnValueOnce(old).mockReturnValueOnce(latest);
        button('Scan scene').click();
        await fixture.whenStable();
        expect(button('Scanning…').disabled).toBe(true);

        snapshot.update(s => ({...s, active_scene_id: 'tower', scene_revision: 8}));
        await fixture.whenStable();
        button('Scan scene').click();
        await fixture.whenStable();
        expect(scanScene).toHaveBeenLastCalledWith(3, 8);

        rejectOld(new Error('The old Castle geometry was unloaded.'));
        await fixture.whenStable();
        expect(root.textContent).not.toContain('old Castle');
        expect(button('Scanning…').disabled).toBe(true);
        finishLatest();
        await vi.waitFor(() => expect(root.textContent).toContain('Checked 2 loaded meshes'));
        expect(button('Scan scene').disabled).toBe(false);
    });
});
