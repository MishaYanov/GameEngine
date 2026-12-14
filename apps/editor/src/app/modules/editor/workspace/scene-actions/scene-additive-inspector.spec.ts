import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {describe, expect, it, vi} from 'vitest';
import {type AdditiveEditorScenes, EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {SceneAdditiveInspector} from './scene-additive-inspector';
import {SceneSwitchService} from './scene-switch.service';

const scenes = [{id: 'main', asset_path: 'scenes/main.json'}, {id: 'second', asset_path: 'scenes/second.json'}];
const membership = (scene_ids: string[]): AdditiveEditorScenes => ({scene_ids, max_scenes: 5});

function mount(read: (generation: number) => Promise<AdditiveEditorScenes>) {
    const generation = signal(1);
    const snapshot = signal({active_scene_id: 'main', revision: 0, scenes});
    const additiveScenes = vi.fn(read);
    TestBed.configureTestingModule({
        imports: [SceneAdditiveInspector],
        providers: [
            {provide: EditorService, useValue: {workspaceGeneration: generation, snapshot, additiveScenes}},
            {provide: ViewportEditorService, useValue: {state: () => null}},
            {provide: SceneSwitchService, useValue: {canSwitch: () => true}},
        ],
    });
    const fixture = TestBed.createComponent(SceneAdditiveInspector);
    fixture.componentRef.setInput('editable', true);
    const root = fixture.nativeElement as HTMLElement;
    fixture.detectChanges();
    return {additiveScenes, fixture, generation, root, snapshot};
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
        let finishOld: (result: AdditiveEditorScenes) => void = () => {};
        const old = new Promise<AdditiveEditorScenes>(resolve => finishOld = resolve);
        const panel = mount(generation => {
            if (generation === 1) return old;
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
        finishOld(membership(['main']));
        await vi.waitFor(() => {
            panel.fixture.detectChanges();
            expect(panel.root.querySelector('[role="alert"]')).toBeNull();
            expect(panel.root.querySelector('[aria-label="Scenes in view"]')?.textContent).toContain('scenes/second.json');
        });
        expect(panel.root.querySelector('[aria-label="Scenes in view"]')?.textContent).not.toContain('scenes/main.json');
    });
});
