import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {describe, expect, it, vi} from 'vitest';
import type {EditorCommand} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {MAX_ACOUSTIC_ZONES, type AcousticZone, type SceneAcoustics} from '../../../../core/editor/scene-acoustics.models';
import {validSceneEnvironment} from '../../../../core/editor/sky.models';
import {SceneEditingService} from '../scene-editing.service';
import {SceneAcousticsEditor} from './scene-acoustics-editor';

const hall: AcousticZone = {id: 'hall', bounds: {min: [0, 0, 0], max: [6, 3, 6]}, priority: 4,
    room: {dry_gain: 1, wet_gain: 0.25, decay_seconds: 1.2, damping: 0.55}};

function setup(initial: SceneAcoustics | null = null) {
    const scene = signal('court');
    const mode = signal<'edit' | 'play'>('edit');
    const revision = signal(17);
    const sceneRevision = signal(5);
    const acoustics = signal(initial);
    const supported = signal(true);
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type !== 'set_scene_acoustics') throw new Error('Unexpected command');
        acoustics.set(command.acoustics);
        revision.update(value => value + 1);
        sceneRevision.update(value => value + 1);
    });
    const settle = vi.fn(async (action: () => Promise<void>) => { await action(); return true; });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {
            capabilities: () => supported() ? {commands: [{name: 'set_scene_acoustics'}]} : null,
            workspaceGeneration: () => 8,
            snapshot: () => ({active_scene_id: scene(), mode: mode(), revision: revision(), scene_revision: sceneRevision(),
                document: {environment: {acoustics: acoustics()}}}), execute,
        }},
        {provide: SceneEditingService, useValue: {withCommittedEdit: settle, error: () => null}},
    ]});
    const fixture = TestBed.createComponent(SceneAcousticsEditor);
    fixture.componentRef.setInput('editable', true);
    fixture.detectChanges();
    const root = fixture.nativeElement as HTMLElement;
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === label)!;
    const field = (label: string) => [...root.querySelectorAll('label')]
        .find(item => item.textContent.trim() === label)?.querySelector('input')!;
    const enter = (label: string, value: string) => {
        const input = field(label);
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        fixture.detectChanges();
    };
    return {acoustics, button, enter, execute, field, fixture, mode, root, scene, sceneRevision, settle, supported};
}

describe('scene acoustic authoring', () => {
    it('validates existing snapshots and rejects invalid identities, room values, shape, and bounds', () => {
        for (const acoustics of [undefined, null, {}, {zones: [hall]}]) {
            expect(validSceneEnvironment({acoustics})).toBe(true);
        }
        for (const zones of [[hall, hall], [{...hall, id: ''}], [{...hall, id: 'inner hall'}], [{...hall, priority: 0.5}],
            [{...hall, priority: 2147483648}], [{...hall, bounds: {min: [0, 0, 0], max: [0, 3, 6]}}],
            [{...hall, bounds: {min: [10_000_000, 0, 0], max: [10_000_000.01, 3, 6]}}],
            [{...hall, room: {...hall.room, dry_gain: Infinity}}], [{...hall, room: {...hall.room, decay_seconds: 0}}],
            [{...hall, source: 'unrecognized'}],
            Array.from({length: MAX_ACOUSTIC_ZONES + 1}, (_, index) => ({...hall, id: `zone-${index}`}))]) {
            expect(validSceneEnvironment({acoustics: {zones}})).toBe(false);
        }
    });

    it('guards invalid drafts and sends one revision-checked edit that preserves existing zones', async () => {
        const page = setup({zones: [hall]});
        expect(page.field('Zone ID').readOnly).toBe(true);
        page.button('Add Zone').click();
        page.fixture.detectChanges();
        page.enter('Zone ID', 'hall');
        expect(page.button('Apply Zone').disabled).toBe(true);
        expect(page.root.textContent).toContain('Zone IDs must be unique');
        page.enter('Zone ID', 'gallery');
        page.enter('Max X', '-4');
        expect(page.button('Apply Zone').disabled).toBe(true);
        page.enter('Max X', '10');
        page.enter('Decay (s)', '8.1');
        expect(page.button('Apply Zone').disabled).toBe(true);
        page.enter('Decay (s)', '3.2');
        page.enter('Priority', '7');
        page.settle.mockImplementationOnce(async action => {
            page.fixture.componentRef.setInput('editable', false);
            page.fixture.detectChanges();
            await action();
            page.fixture.componentRef.setInput('editable', true);
            return true;
        });
        page.button('Apply Zone').click();
        await page.fixture.whenStable();
        const gallery = {id: 'gallery', bounds: {min: [-4, -1, -4], max: [10, 3, 4]}, priority: 7,
            room: {dry_gain: 1, wet_gain: 0.25, decay_seconds: 3.2, damping: 0.55}};
        expect(page.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_scene_acoustics', acoustics: {zones: [hall, gallery]}}, 8, 17);
        expect(page.field('Zone ID').value).toBe('gallery');
        expect(page.field('Zone ID').readOnly).toBe(true);
        expect(document.activeElement).toBe(page.root.querySelector('select'));
        page.button('Remove Zone').click();
        await page.fixture.whenStable();
        expect(page.execute).toHaveBeenLastCalledWith({type: 'set_scene_acoustics', acoustics: {zones: [hall]}}, 8, 18);
        page.button('Remove Zone').click();
        await page.fixture.whenStable();
        expect(page.execute).toHaveBeenLastCalledWith({type: 'set_scene_acoustics', acoustics: null}, 8, 19);
        expect(page.acoustics()).toBeNull();
        expect(document.activeElement).toBe(page.button('Add Zone'));
    });

    it('cancels stale or Play-mode authoring and resets drafts when the scene changes', async () => {
        const page = setup({zones: [hall]});
        page.enter('Reverb gain', '0.75');
        expect(page.root.querySelector('select')?.disabled).toBe(true);
        expect(page.button('Add Zone').disabled).toBe(true);
        expect(page.button('Remove Zone').disabled).toBe(true);
        page.settle.mockImplementationOnce(async action => { page.sceneRevision.set(6); await action(); return true; });
        page.button('Apply Zone').click();
        await page.fixture.whenStable();
        expect(page.execute).not.toHaveBeenCalled();
        expect(page.root.querySelector('[role="alert"]')?.textContent).toContain('scene changed');
        page.scene.set('new-room');
        page.fixture.detectChanges();
        expect(page.field('Reverb gain').value).toBe('0.25');
        expect(page.root.querySelector('[role="alert"]')).toBeNull();
        page.mode.set('play');
        page.fixture.detectChanges();
        expect(page.root.querySelector('fieldset')?.disabled).toBe(true);
        page.supported.set(false);
        page.fixture.detectChanges();
        expect(page.root.querySelector('fieldset')).toBeNull();
    });

    it('focuses a new ID, gives the keyboard a route back, and labels authored controls', async () => {
        const page = setup();
        page.button('Add Zone').click();
        await page.fixture.whenStable();
        expect(document.activeElement).toBe(page.field('Zone ID'));
        const audit = await axe.run(page.root, {rules: {'color-contrast': {enabled: false}}});
        expect(audit.violations.map(issue => issue.id)).toEqual([]);
        page.button('Discard Draft').click();
        await page.fixture.whenStable();
        expect(document.activeElement).toBe(page.button('Add Zone'));
    });
});
