import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {describe, expect, it, vi} from 'vitest';
import type {EditorCommand} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {SceneNavigation} from '../../../../core/editor/npc-navigation.models';
import {SceneNavigationInspector} from './scene-navigation-inspector';

describe('Scene navigation', () => {
    it('validates the draft and publishes bake and clear under the active scene revision', async () => {
        const navigation = signal<SceneNavigation | null>(null);
        const revision = signal(8);
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type === 'set_scene_navigation') navigation.set(command.navigation);
            revision.update(value => value + 1);
        });
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
            capabilities: () => ({commands: [{name: 'set_scene_navigation'}]}),
            workspaceGeneration: () => 3,
            snapshot: () => ({active_scene_id: 'valley', revision: revision(), document: {navigation: navigation()}}),
            execute,
        }}]});
        const fixture = TestBed.createComponent(SceneNavigationInspector);
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const draft = root.querySelector<HTMLTextAreaElement>('textarea')!;
        const buttons = Array.from(root.querySelectorAll('button'));
        const [bake, clear] = buttons;
        const initial = draft.value;
        expect(clear.disabled).toBe(true);

        draft.value = '{"schema_version":1,"cells":[]}';
        draft.dispatchEvent(new Event('input'));
        bake.click();
        await fixture.whenStable();
        expect(root.querySelector('[role=status]')?.textContent).toContain('ordered bounds');
        expect(execute).not.toHaveBeenCalled();

        const ready = {...JSON.parse(initial), followers: [{actor: 'guard', destination: 'gate'}]};
        draft.value = JSON.stringify(ready);
        draft.dispatchEvent(new Event('input'));
        bake.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'set_scene_navigation', navigation: ready}, 3, 8);
        expect(root.textContent).toContain('Cells 1');
        expect(root.textContent).toContain('Followers 1');
        expect(clear.disabled).toBe(false);

        clear.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_navigation', navigation: null}, 3, 9);
        expect(clear.disabled).toBe(true);
    });

    it('adds selected real floor bounds to the draft until the author applies the bake', async () => {
        const cell = {id: 'great-hall-floor', min: [-1, -2], max: [4, 8], floor_y: 2, ceiling_y: 5};
        const navigationFloorCells = vi.fn(async () => [cell]);
        const execute = vi.fn(async () => undefined);
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
            capabilities: () => ({commands: [{name: 'set_scene_navigation'}]}),
            workspaceGeneration: () => 3,
            snapshot: () => ({active_scene_id: 'valley', revision: 8, selection: [cell.id], document: {}}),
            navigationFloorCells, execute,
        }}]});
        const fixture = TestBed.createComponent(SceneNavigationInspector);
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const control = [...root.querySelectorAll('button')].find(button => button.textContent === 'Add Selected Floors')!;
        control.click();
        await fixture.whenStable();
        expect(navigationFloorCells).toHaveBeenCalledWith(3);
        expect(JSON.parse(root.querySelector('textarea')!.value).cells).toEqual([cell]);
        expect(execute).not.toHaveBeenCalled();
        [...root.querySelectorAll('button')].find(button => button.textContent === 'Bake navigation')!.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'set_scene_navigation', navigation: {
            schema_version: 1, cells: [cell], gates: [], followers: [],
        }}, 3, 8);
    });
});
