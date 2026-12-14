import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {describe, expect, it, vi} from 'vitest';
import {type AdditiveEditorScenes, EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneAdditiveInspector} from './scene-additive-inspector';
import {SceneSwitchService} from './scene-switch.service';

const scenes = [{id: 'main', asset_path: 'scenes/main.json'}, {id: 'second', asset_path: 'scenes/second.json'}];
const membership = (scene_ids: string[]): AdditiveEditorScenes => ({scene_ids, max_scenes: 5});

function deferred<T>() {
    let resolve!: (value: T) => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<T>((yes, no) => {
        resolve = yes;
        reject = no;
    });
    return {promise, resolve, reject};
}

function mount(read: (generation: number) => Promise<AdditiveEditorScenes>) {
    const generation = signal(1);
    const snapshot = signal({
        active_scene_id: 'main', revision: 0, scenes, selection: ['gate'],
        project: {world_regions: [{world: 'main', scene: 'second'}]},
    });
    const additiveScenes = vi.fn(read);
    const setAdditiveScene = vi.fn<EditorService['setAdditiveScene']>();
    const execute = vi.fn<(...args: Parameters<EditorService['execute']>) => Promise<void>>();
    TestBed.configureTestingModule({
        imports: [SceneAdditiveInspector],
        providers: [
            {provide: EditorService, useValue: {workspaceGeneration: generation, snapshot, additiveScenes, setAdditiveScene, execute}},
            {provide: ViewportEditorService, useValue: {state: () => null}},
            {provide: SceneSwitchService, useValue: {canSwitch: () => true}},
        ],
    });
    const fixture = TestBed.createComponent(SceneAdditiveInspector);
    fixture.componentRef.setInput('editable', true);
    const root = fixture.nativeElement as HTMLElement;
    fixture.detectChanges();
    const button = (label: string) => Array.from(root.querySelectorAll('button')).find(item => item.textContent?.trim() === label)!;
    const settle = async () => {
        await fixture.whenStable();
        fixture.detectChanges();
    };
    return {additiveScenes, fixture, generation, root, snapshot, button, setAdditiveScene, execute, settle};
}

describe('Additive Scene View', () => {
    it('reads once per active scene instead of subscribing to editor queue state', async () => {
        const queue = signal(0);
        const panel = mount(async () => {
            queue();
            return membership(['main']);
        });
        await panel.fixture.whenStable();
        expect(panel.additiveScenes).toHaveBeenCalledTimes(1);
        queue.set(1);
        panel.fixture.detectChanges();
        await panel.fixture.whenStable();
        expect(panel.additiveScenes).toHaveBeenCalledTimes(1);
        panel.snapshot.update(value => ({...value, active_scene_id: 'second'}));
        panel.fixture.detectChanges();
        await panel.fixture.whenStable();
        expect(panel.additiveScenes).toHaveBeenCalledTimes(2);
    });

    it('ignores a previous workspace response and clears a read error when the scope changes', async () => {
        const old = deferred<AdditiveEditorScenes>();
        const panel = mount(generation => {
            if (generation === 1) return old.promise;
            if (generation === 2) return Promise.reject(new Error('Read failed'));
            return Promise.resolve(membership(['second']));
        });
        panel.generation.set(2);
        panel.fixture.detectChanges();
        await vi.waitFor(() => {
            panel.fixture.detectChanges();
            expect(panel.root.querySelector('[role="alert"]')?.textContent ?? '').toContain('Read failed');
        });
        panel.generation.set(3);
        panel.snapshot.update(value => ({...value, active_scene_id: 'second'}));
        panel.fixture.detectChanges();
        old.resolve(membership(['main']));
        await vi.waitFor(() => {
            panel.fixture.detectChanges();
            expect(panel.root.querySelector('[role="alert"]')).toBeNull();
            expect(panel.root.querySelector('[aria-label="Scenes in view"]')?.textContent).toContain('scenes/second.json');
        });
        expect(panel.root.querySelector('[aria-label="Scenes in view"]')?.textContent).not.toContain('scenes/main.json');
    });

    it('keeps the new visibility request pending when an earlier visit to the same scene completes', async () => {
        const old = deferred<AdditiveEditorScenes>();
        const current = deferred<AdditiveEditorScenes>();
        const panel = mount(async () => membership(['main', 'second']));
        panel.setAdditiveScene.mockReturnValueOnce(old.promise).mockReturnValueOnce(current.promise);
        await panel.settle();
        panel.button('Remove').click();
        panel.fixture.detectChanges();
        expect(panel.button('Remove').disabled).toBe(true);

        for (const scene of ['second', 'main']) {
            panel.snapshot.update(value => ({...value, active_scene_id: scene, revision: value.revision + 1}));
            panel.fixture.detectChanges();
            await panel.settle();
            expect(panel.button('Remove').disabled).toBe(false);
        }
        panel.button('Remove').click();
        expect(panel.setAdditiveScene).toHaveBeenLastCalledWith('second', false, 1, 2);
        old.resolve(membership(['main']));
        await old.promise;
        panel.fixture.detectChanges();
        expect(panel.button('Remove').disabled).toBe(true);
        expect(panel.root.querySelector('ul')?.textContent).toContain('scenes/second.json');
        current.resolve(membership(['main']));
        await current.promise;
        panel.fixture.detectChanges();
        expect(panel.root.querySelector('ul')?.textContent).not.toContain('scenes/second.json');
    });

    it('keeps move errors with the original scene and reports current failures', async () => {
        const old = deferred<void>();
        const panel = mount(async () => membership(['main', 'second']));
        panel.execute.mockReturnValueOnce(old.promise).mockRejectedValueOnce(new Error('Destination conflict'));
        await panel.settle();
        panel.button('Move Selection Here').click();
        expect(panel.execute).toHaveBeenCalledWith({type: 'move_scene_objects', scene_id: 'second', keys: ['gate']}, 1, 0);
        panel.snapshot.update(value => ({...value, active_scene_id: 'second', revision: 1}));
        panel.fixture.detectChanges();
        await panel.settle();
        old.reject(new Error('Old move'));
        await old.promise.catch(() => {});
        panel.fixture.detectChanges();
        expect(panel.root.querySelector('[role="alert"]')).toBeNull();
        panel.button('Move Selection Here').click();
        await panel.settle();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('Destination conflict');
        expect(panel.button('Move Selection Here').disabled).toBe(false);
    });

    it('ignores late runtime control feedback after replacing the workspace', async () => {
        const old = deferred<void>();
        const panel = mount(async () => membership(['main', 'second']));
        panel.execute.mockReturnValueOnce(old.promise);
        await panel.settle();
        panel.root.querySelector<HTMLInputElement>('details input[role="combobox"]')!.click();
        panel.fixture.detectChanges();
        panel.root.querySelector<HTMLElement>('details [role="option"]')!.click();
        panel.fixture.detectChanges();
        const fields = panel.root.querySelectorAll<HTMLInputElement>('.runtime-actions input');
        fields[0].value = ' load ';
        fields[1].value = ' unload ';
        panel.button('Apply Controls').click();
        expect(panel.execute).toHaveBeenCalledWith({
            type: 'set_project',
            project: {...panel.snapshot().project, region_controls: [{scene: 'second', load_action: 'load', unload_action: 'unload'}]},
        }, 1, 0);
        panel.generation.set(2);
        panel.fixture.detectChanges();
        await panel.settle();
        expect(panel.button('Remove').disabled).toBe(false);
        old.resolve();
        await old.promise;
        panel.fixture.detectChanges();
        expect(panel.root.querySelector('[role="status"]')).toBeNull();
    });
});
