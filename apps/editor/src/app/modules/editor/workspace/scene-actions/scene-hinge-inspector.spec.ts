import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import type {EditorCommand, EditorSnapshot, ProjectData, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {rigidBodyDefaults, type RigidBodyHinge, type RigidBodyScene} from '../../../../core/editor/rigid-body.models';
import {SceneEditingService} from '../scene-editing.service';
import {SceneHingeInspector} from './scene-hinge-inspector';

const frame: SceneEntity = {
    key: 'frame', name: 'Frame', model_path: '', renderable: false, active: true,
    transform: {position: [0, 0, 0], rotation: [0, Math.PI / 2, 0], scale: [3, 3, 3]},
};
const door: SceneEntity = {
    ...frame, key: 'door', name: 'Door',
    transform: {position: [0, 0, 2], rotation: [0, 0, 0], scale: [1, 1, 1]},
};
const hinge: RigidBodyHinge = {
    body1: frame.key, body2: door.key, local_anchor1: [-1, 0, 0], local_anchor2: [0, 0, -1], local_axis: [0, 1, 0],
    limits: [-Math.PI / 2, Math.PI / 2], motor: {target_angle: Math.PI / 6, stiffness: 50, damping: 5, max_force: 100},
};
const hall: RigidBodyScene = {
    scene_id: 'hall', gravity: [0, -7, 0],
    bodies: [{entity: frame.key, settings: {...rigidBodyDefaults, body_type: 'fixed'}},
        {entity: door.key, settings: rigidBodyDefaults}],
};
const yard: RigidBodyScene = {scene_id: 'yard', gravity: [0, -3, 0], bodies: [{entity: 'ball', settings: rigidBodyDefaults}]};
const project: ProjectData = {
    schema_version: 1, name: 'Door study', scenes: [{id: 'hall', asset_path: 'hall.json'}, {id: 'yard', asset_path: 'yard.json'}],
    startup_scene_id: 'yard', fixed_hz: 60, max_catchup_steps: 4, behaviors: [], behavior_definitions: [],
    gameplay_settings: {weather: 'clear'},
};

async function setup(options: {
    scene?: RigidBodyScene;
    selection?: readonly string[];
    withCommittedEdit?: (action: () => Promise<void>) => Promise<boolean>;
} = {}) {
    const snapshot = signal<Pick<EditorSnapshot, 'revision'|'active_scene_id'|'mode'|'transaction'|'selection'|'project'> &
        {document: {entities: readonly SceneEntity[]}}>({
        revision: 8, active_scene_id: 'hall', mode: 'edit', transaction: null, selection: options.selection ?? [frame.key],
        document: {entities: [frame, door]}, project: {...project, rigid_body_scenes: [options.scene ?? hall, yard]},
    });
    const generation = signal(3);
    const execute = vi.fn(async (command: EditorCommand, _generation: number, _revision: number) => {
        if (command.type === 'set_project') snapshot.update(state => ({...state, project: command.project, revision: state.revision + 1}));
    });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {
            snapshot, execute, workspaceGeneration: generation, capabilities: () => ({commands: [{name: 'set_project'}]}),
        }},
        ...(options.withCommittedEdit ? [{provide: SceneEditingService, useValue: {
            withCommittedEdit: options.withCommittedEdit, error: () => null,
        }}] : []),
    ]});
    const fixture = TestBed.createComponent(SceneHingeInspector);
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    root.querySelector('details')!.open = true;
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === label)!;
    const field = (label: string) => [...root.querySelectorAll('input')].find(
        item => (item.getAttribute('aria-label') ?? item.labels?.[0]?.textContent?.trim()) === label,
    )!;
    const enter = async (label: string, value: string) => {
        const input = field(label);
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    const click = async (item: HTMLElement) => {
        item.click();
        await fixture.whenStable();
    };
    const chooseExisting = async () => {
        const select = root.querySelector('select')!;
        select.selectedIndex = 1;
        select.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
    };
    return {snapshot, generation, execute, fixture, root, button, field, enter, click, chooseExisting};
}

it('authors a world-aligned pivot, degree limits and motor in one scoped project change', async () => {
    const {snapshot, execute, root, field, button, enter, click} = await setup();
    expect(Number(field('Body A anchor X (m)').value)).toBeCloseTo(-1);
    expect(Number(field('Body B anchor Z (m)').value)).toBeCloseTo(-1);
    await enter('Body A anchor X (m)', '1');
    await click(button('Match Anchors'));
    expect(Number(field('Body B anchor X (m)').value)).toBeCloseTo(0);
    expect(Number(field('Body B anchor Z (m)').value)).toBeCloseTo(-3);
    await click(field('Limit rotation'));
    await enter('Minimum angle (°)', '0');
    await enter('Maximum angle (°)', '80');
    await click(field('Enable motor'));
    await enter('Target angle (°)', '30');
    await click(button('Add Hinge'));

    const result = snapshot().project.rigid_body_scenes?.[0].hinges?.[0];
    expect(result).toMatchObject({body1: frame.key, body2: door.key, local_axis: [0, 1, 0],
        limits: [0, 80 * Math.PI / 180], motor: {target_angle: Math.PI / 6, stiffness: 50, damping: 5, max_force: 100}});
    expect(result?.local_anchor1[0]).toBeCloseTo(1);
    expect(result?.local_anchor1[1]).toBeCloseTo(0);
    expect(result?.local_anchor1[2]).toBeCloseTo(0);
    expect(result?.local_anchor2[2]).toBeCloseTo(-3);
    expect(execute).toHaveBeenCalledExactlyOnceWith({
        type: 'set_project', project: {...project, rigid_body_scenes: [{...hall, hinges: [result]}, yard]},
    }, 3, 8);
    expect(root.querySelector('select')!.selectedOptions[0].textContent).toContain('Frame');
    expect(button('Apply Hinge').disabled).toBe(true);
});

it('blocks a reversed duplicate and updates or removes the existing hinge without changing other data', async () => {
    const scene = {...hall, hinges: [hinge]};
    const {snapshot, execute, fixture, root, button, field, enter, click, chooseExisting} =
        await setup({scene, selection: [door.key]});
    expect(button('Add Hinge').disabled).toBe(true);
    expect(root.textContent).toContain('already share a hinge');
    await chooseExisting();
    expect(button('Apply Hinge').disabled).toBe(true);
    expect([...root.querySelectorAll<HTMLInputElement>('[role="combobox"]')].every(picker => picker.disabled)).toBe(true);
    await enter('Damping', '6');
    snapshot.update(state => ({...state, revision: 9, project: {...state.project, game_hud: 'hud.json',
        rigid_body_scenes: [{...scene, hinges: [{...hinge}]}, yard]},
    }));
    await fixture.whenStable();
    expect(field('Damping').value).toBe('6');
    await click(button('Apply Hinge'));
    expect(execute).toHaveBeenCalledExactlyOnceWith({
        type: 'set_project', project: {...project, game_hud: 'hud.json',
            rigid_body_scenes: [{...hall, hinges: [{...hinge, motor: {...hinge.motor, damping: 6}}]}, yard]},
    }, 3, 9);
    await click(button('Remove Hinge'));
    expect(execute).toHaveBeenLastCalledWith({
        type: 'set_project', project: {...project, game_hud: 'hud.json',
            rigid_body_scenes: [{...hall, hinges: []}, yard]},
    }, 3, 10);
    expect(root.textContent).toContain('Hinge removed.');
});

it('blocks zero axes, reversed limits, out-of-range motor targets and non-dynamic pairs', async () => {
    const {snapshot, execute, fixture, root, button, field, enter, click} = await setup();
    await enter('Axis Y', '0');
    expect(button('Add Hinge').disabled).toBe(true);
    expect(root.textContent).toContain('nonzero axis');
    await enter('Axis Y', '1');
    await click(field('Limit rotation'));
    await enter('Minimum angle (°)', '30');
    await enter('Maximum angle (°)', '20');
    expect(button('Add Hinge').disabled).toBe(true);
    expect(root.textContent).toContain('Maximum angle must be at least the minimum');
    await enter('Maximum angle (°)', '50');
    await click(field('Enable motor'));
    expect(button('Add Hinge').disabled).toBe(true);
    expect(root.textContent).toContain('Target angle must be within the hinge limits');
    await enter('Target angle (°)', '45');
    await enter('Maximum force', '100001');
    expect(button('Add Hinge').disabled).toBe(true);
    await enter('Maximum force', '100000');
    expect(button('Add Hinge').disabled).toBe(false);
    snapshot.update(state => ({...state, project: {...state.project, rigid_body_scenes: [
        {...hall, bodies: hall.bodies.map(body => ({...body, settings: {...rigidBodyDefaults, body_type: 'fixed'}}))}, yard,
    ]}}));
    await fixture.whenStable();
    expect(button('Add Hinge').disabled).toBe(true);
    expect(root.textContent).toContain('At least one hinge body must be Dynamic');
    expect(execute).not.toHaveBeenCalled();
});

it('does not apply the pending edit to another workspace and disables authoring in Play', async () => {
    let resume!: () => void;
    const waiting = new Promise<void>(resolve => resume = resolve);
    const {snapshot, generation, execute, fixture, button} = await setup({
        withCommittedEdit: async action => {
            await waiting;
            await action();
            return true;
        },
    });
    button('Add Hinge').click();
    generation.set(4);
    resume();
    await fixture.whenStable();
    expect(execute).not.toHaveBeenCalled();
    expect(button('Add Hinge').disabled).toBe(false);
    snapshot.update(state => ({...state, mode: 'play'}));
    await fixture.whenStable();
    expect(button('Add Hinge').disabled).toBe(true);
});
