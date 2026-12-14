import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EditorCommand, ProjectData} from '../../../../core/editor/editor.models';
import {DEFAULT_GAME_INPUT} from '../../../../core/game-input/game-input.models';
import {ExpeditionSettings} from './expedition-settings';

const project: ProjectData = {
    name: 'My village', schema_version: 3, startup_scene_id: 'lane',
    scenes: [{id: 'lane', asset_path: 'scenes/lane.json'}],
    fixed_hz: 90, max_catchup_steps: 4, behaviors: [], behavior_definitions: [],
    input_profile: {...DEFAULT_GAME_INPUT, actions: [
        {id: 'jump', key: 'space'}, {id: 'interact', key: 'f', animation_parameter: 'Open'},
    ], mouse_actions: [{id: 'interact', button: 'left'}]},
};

async function setup(initial: ProjectData = project) {
    const generation = signal(2);
    const snapshot = signal({
        revision: 4, active_scene_id: 'lane', mode: 'edit', transaction: null, project: initial,
        document: {bindings: {timber: 'log'}, entities: [
            {name: 'Keeper', key: 'actor', renderable: true},
            {name: 'Log', key: 'log', renderable: true},
            {name: 'Child', key: 'child', renderable: true, parent: 'log'},
            {name: 'Rock', key: 'rock', renderable: true, collider: {}},
        ]},
    });
    const execute = vi.fn(async (command: EditorCommand, _generation: number, _revision: number) => {
        if (command.type === 'set_project') {
            snapshot.update(previous => ({...previous, project: command.project, revision: previous.revision + 1}));
        }
    });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {snapshot, execute, workspaceGeneration: generation}},
    ]});
    const fixture = TestBed.createComponent(ExpeditionSettings);
    fixture.componentRef.setInput('module', {
        id: 'expedition', label: 'Expedition', description: 'Meet the keeper.', scene_roles: {},
        default_roles: ['keeper', 'timber'].map(name => ({name, label: name, requirement_hint: 'Active root.'})),
    });
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === label)!;
    const enter = async (label: string, value: string) => {
        const field = [...root.querySelectorAll('input')].find(item => item.labels?.[0]?.textContent.trim() === label)!;
        field.value = value;
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    return {fixture, root, snapshot, generation, execute, button, enter};
}

describe('Expedition authoring', () => {
    it('uses one revision-checked project edit and preserves custom controls and unrelated settings', async () => {
        const {fixture, snapshot, button, execute, enter} = await setup();
        await enter('Day length (seconds)', '150');
        await enter('Keeper name', 'Lena');
        snapshot.update(before => ({...before, revision: 5, project: {...before.project, name: 'Renamed'}}));
        await fixture.whenStable();
        button('Enable expedition').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'set_project', project: {
            ...project, name: 'Renamed', gameplay_module: 'expedition',
            input_profile: {...project.input_profile, actions: [
                ...project.input_profile!.actions!, {id: 'inventory', key: 'i'}, {id: 'heal', key: 'h'},
            ]},
            gameplay_settings: expect.objectContaining({day_seconds: 150, keeper_name: 'Lena', resource_target: 2}),
        }}, 2, 5);
        expect(button('Apply settings')).toBeTruthy();
    });

    it('validates numeric and UTF-8 limits and resets drafts on workspace changes', async () => {
        const {fixture, button, enter, generation, execute} = await setup();
        await enter('Maximum health', '1');
        expect(button('Enable expedition').disabled).toBe(true);
        await enter('Maximum health', '100');
        await enter('Keeper name', '빛'.repeat(9));
        expect(button('Enable expedition').disabled).toBe(true);
        generation.set(3);
        await fixture.whenStable();
        expect(button('Enable expedition').disabled).toBe(false);
        expect(execute).not.toHaveBeenCalled();
    });

    it('only offers compatible unassigned scene roots and sends a scoped binding command', async () => {
        const {fixture, root, execute} = await setup();
        const picker = root.querySelector<HTMLElement>('[data-expedition-role="keeper"]')!;
        picker.querySelector('input')!.click();
        await fixture.whenStable();
        const options = picker.querySelectorAll<HTMLElement>('[role=option]');
        expect(options).toHaveLength(1);
        options[0].click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({
            type: 'set_scene_binding', scene_id: 'lane', name: 'keeper', target: {kind: 'assign', key: 'actor'},
        }, 2, 4);
    });

    it('keeps projects with another gameplay module intact', async () => {
        const {root, execute} = await setup({...project, gameplay_module: 'campaign', gameplay_settings: {stage: 3}});
        expect(root.textContent).toContain('Another gameplay module');
        expect(root.querySelector('fieldset')).toBeNull();
        expect(execute).not.toHaveBeenCalled();
    });

    it('prevents silent key conflicts and incompatible legacy settings', async () => {
        const {fixture, root, snapshot, button, execute} = await setup();
        const interact = [...root.querySelectorAll('select')].find(item => item.labels?.[0]?.textContent.trim().startsWith('Interact'))!;
        interact.selectedIndex = [...interact.options].findIndex(option => option.textContent === 'W');
        interact.dispatchEvent(new Event('input', {bubbles: true}));
        interact.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
        expect(button('Enable expedition').disabled).toBe(true);
        expect(root.textContent).toContain('movement key');
        snapshot.update(before => ({...before, project: {...project, gameplay_settings: {weather: 'clear'}}}));
        await fixture.whenStable();
        expect(root.querySelector('fieldset')).toBeNull();
        expect(root.textContent).toContain('incompatible settings');
        expect(execute).not.toHaveBeenCalled();
    });

    it('labels all controls and role pickers', async () => {
        const {root} = await setup();
        const result = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(result.violations.map(issue => issue.id)).toEqual([]);
    });
});
