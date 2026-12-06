import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {EditorCommand, ProjectData} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {validWorldResidencies, WORLD_RESIDENCY_LIMITS, type WorldResidency} from '../../../../core/editor/world-residency.models';
import {SceneEditingService} from '../scene-editing.service';
import {WorldResidencyBudget} from './world-residency-budget';

const otherBudget: WorldResidency = {world: 'other', max_resident_cells: 3};
const regions = [{world: 'forest', scene: 'forest-cell'}, {world: 'other', scene: 'other-cell'}].map(region => ({
    ...region, bounds: {min: [-1, -1, -1] as const, max: [1, 1, 1] as const}, preload_distance: 4, release_distance: 5,
}));

it('authors exact optional budgets through SetProject and retains the other world when resetting defaults', async () => {
    const project = signal<ProjectData>({schema_version: 3, name: 'World', startup_scene_id: 'forest', fixed_hz: 60,
        max_catchup_steps: 6, scenes: [], behaviors: [], behavior_definitions: [], world_regions: regions,
        world_residency: [otherBudget]});
    const revision = signal(7);
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type === 'set_project') project.set(command.project);
        revision.update(value => value + 1);
    });
    let replaceBudget = false;
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {workspaceGeneration: () => 3, execute,
            snapshot: () => ({active_scene_id: 'forest', mode: 'edit', revision: revision(), project: project()})}},
        {provide: SceneEditingService, useValue: {withCommittedEdit: async (commit: () => Promise<void>) => {
            if (replaceBudget) {
                project.update(value => ({...value, world_residency: [otherBudget, {world: 'forest', max_resident_cells: 5}]}));
                revision.set(10);
            }
            await commit();
            return true;
        }}},
    ]});
    const fixture = TestBed.createComponent(WorldResidencyBudget);
    fixture.componentRef.setInput('world', 'forest');
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === label)!;
    const field = (label: string) => [...root.querySelectorAll('label')].find(item => item.textContent.trim() === label)!.querySelector('input')!;
    const enter = async (label: string, value: string) => {
        const input = field(label);
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    await enter('Maximum resident cells', '9');
    const apply = button('Apply Residency Budgets');
    expect(apply.disabled).toBe(true);
    await enter('Maximum resident cells', '2');
    await enter('Logical GPU assets (bytes)', '1.5');
    expect(apply.disabled).toBe(true);
    await enter('Logical GPU assets (bytes)', '10000001');
    apply.click();
    await vi.waitFor(() => expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project', project: expect.objectContaining({
        world_residency: [otherBudget, {world: 'forest', max_resident_cells: 2, max_live_gpu_bytes: 10000001}],
    })}, 3, 7));
    await fixture.whenStable();
    expect(field('Logical GPU assets (bytes)').value).toBe('10000001');
    expect(button('Use Engine Defaults').disabled).toBe(false);
    button('Use Engine Defaults').click();
    await fixture.whenStable();
    expect(apply.disabled).toBe(false);
    apply.click();
    await vi.waitFor(() => expect(project().world_residency).toEqual([otherBudget]));

    await enter('Retained CPU source (bytes)', '4096');
    replaceBudget = true;
    apply.click();
    await vi.waitFor(() => expect(root.querySelector('[role="alert"]')?.textContent).toContain('budgets changed'));
    expect(execute).toHaveBeenCalledTimes(2);
});

it('accepts legacy omissions and rejects duplicate worlds, cell IDs and excess budgets', () => {
    expect(validWorldResidencies([], undefined)).toBe(true);
    expect(validWorldResidencies([{world: 'forest', ...WORLD_RESIDENCY_LIMITS}], regions)).toBe(true);
    expect(validWorldResidencies([{world: 'forest', max_live_gpu_bytes: null}], regions)).toBe(true);
    expect(validWorldResidencies([otherBudget, otherBudget], regions)).toBe(false);
    expect(validWorldResidencies([{world: 'forest-cell', max_live_gpu_bytes: 1}], regions)).toBe(false);
    expect(validWorldResidencies([{world: 'forest', max_live_gpu_bytes: 0}], regions)).toBe(false);
    expect(validWorldResidencies([{world: 'forest', max_retained_cpu_bytes: 700_000_000}], regions)).toBe(false);
    expect(validWorldResidencies([{world: 'forest', unknown: true}], regions)).toBe(false);
});
