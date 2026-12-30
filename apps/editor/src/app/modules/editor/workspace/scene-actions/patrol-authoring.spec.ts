import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {describe, expect, it, vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import {SceneNavigationInspector} from './scene-navigation-inspector';

const guard = {actor: 'guard', destination: 'marker1', arrival_radius: 0.4, patrol: {wait_seconds: 2, pause_distance: 3}};
const navigation = {
    schema_version: 1,
    cells: [{id: 'floor', min: [0, 0], max: [5, 5], floor_y: 0, ceiling_y: 3}],
    gates: [], followers: [guard],
};

async function setup() {
    const motor = {enabled: true, settings: {walk_speed: 4, ground_probe: 0.02, step_height: 0.25}};
    const entities = ['guard', 'scout', 'marker1', 'marker2', 'disabled'].map(key => ({
        key, name: key, transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        collider: {kind: 'box', half_extents: [0.3, 0.8, 0.3], offset: [0, 0, 0]},
        character_controller: key.startsWith('marker') ? null : motor, collision_enabled: key !== 'disabled',
    }));
    const execute = vi.fn(async () => undefined);
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        capabilities: () => ({commands: [{name: 'set_scene_navigation'}]}),
        workspaceGeneration: () => 3,
        snapshot: () => ({active_scene_id: 'level', revision: 8, document: {navigation, entities}}),
        execute,
    }}]});
    const fixture = TestBed.createComponent(SceneNavigationInspector);
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const button = (name: string) => [...root.querySelectorAll('button')].find(b => b.textContent.trim() === name)!;
    const click = async (name: string) => {
        button(name).click();
        await fixture.whenStable();
    };
    await click('Edit patrol routes');
    const panel = root.querySelector('editor-patrol-authoring')!;
    const pick = async (index: number, name: string) => {
        const picker = panel.querySelectorAll('editor-search-picker')[index];
        picker.querySelector('input')!.click();
        await fixture.whenStable();
        const options = [...picker.querySelectorAll<HTMLElement>('[role=option]')];
        if (!index) expect(options.map(item => item.querySelector('span')?.textContent)).toEqual(['guard', 'scout']);
        options.find(item => item.querySelector('span')?.textContent === name)!.click();
        await fixture.whenStable();
    };
    const draft = () => JSON.parse(root.querySelector('textarea')!.value);
    return {button, click, draft, panel, pick, fixture, execute};
}

describe('Patrol authoring', () => {
    it('copies only timing and radius into another route and stages a single revision-checked bake', async () => {
        const {click, draft, panel, pick, execute} = await setup();
        await pick(0, 'scout');
        await pick(1, 'marker2');
        await click('Copy timing');
        const report = await axe.run(panel, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(issue => issue.id)).toEqual([]);
        await click('Add patrol to draft');
        const next = {...navigation, followers: [guard, {...guard, actor: 'scout', destination: 'marker2'}]};
        expect(draft()).toEqual(next);
        expect(execute).not.toHaveBeenCalled();
        await click('Bake navigation');
        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'set_scene_navigation', navigation: next}, 3, 8);
    });

    it('rejects invalid times and keeps edits and removal in the draft', async () => {
        const {button, click, draft, panel, fixture, execute} = await setup();
        await click('Edit');
        const wait = panel.querySelectorAll<HTMLInputElement>('input[inputmode=decimal]')[1];
        wait.value = '61';
        wait.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(button('Update draft patrol').disabled).toBe(true);
        expect(draft()).toEqual(navigation);
        wait.value = '0';
        wait.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Update draft patrol');
        expect(draft().followers).toEqual([{...guard, patrol: {...guard.patrol, wait_seconds: 0}}]);
        await click('Remove');
        expect(draft()).toEqual({...navigation, followers: []});
        expect(execute).not.toHaveBeenCalled();
    });
});
