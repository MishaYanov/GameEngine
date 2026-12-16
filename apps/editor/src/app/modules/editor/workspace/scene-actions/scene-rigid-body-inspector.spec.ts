import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import type {EditorCommand, EditorSnapshot, ProjectData, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {rigidBodyDefaults, type RigidBodyScene} from '../../../../core/editor/rigid-body.models';
import {SceneEditingService} from '../scene-editing.service';
import {SceneRigidBodyInspector} from './scene-rigid-body-inspector';

const crate: SceneEntity = {
    key: 'crate', name: 'Practice crate', model_path: '', renderable: false, active: true, collision_enabled: true,
    transform: {position: [0, 2, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
    collider: {kind: 'oriented_box', half_extents: [.5, .5, .5], offset: [0, 0, 0]},
};
const other: SceneEntity = {...crate, key: 'stand', name: 'Support stand'};
const project: ProjectData = {
    schema_version: 1, name: 'Physics study', scenes: [{id: 'hall', asset_path: 'hall.json'}, {id: 'yard', asset_path: 'yard.json'}],
    startup_scene_id: 'yard', fixed_hz: 60, max_catchup_steps: 4, behaviors: [], behavior_definitions: [],
    gameplay_settings: {weather: 'clear'},
};

async function setup(
    physics?: readonly RigidBodyScene[], entity = crate, withCommittedEdit?: (apply: () => Promise<void>) => Promise<boolean>,
) {
    const snapshot = signal({
        revision: 8, active_scene_id: 'hall', mode: 'edit', transaction: null, selection: [entity.key],
        document: {entities: [entity, other]}, project: physics ? {...project, rigid_body_scenes: physics} : project,
    } satisfies Pick<EditorSnapshot, 'revision' | 'active_scene_id' | 'mode' | 'transaction' | 'selection' | 'project'> &
        {document: {entities: readonly SceneEntity[]}});
    const execute = vi.fn(async (command: EditorCommand, _generation: number, _revision: number) => {
        if (command.type === 'set_project') snapshot.update(state => ({...state, revision: state.revision + 1, project: command.project}));
    });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {
            snapshot, execute, workspaceGeneration: signal(3), capabilities: () => ({commands: [{name: 'set_project'}]}),
        }},
        ...(withCommittedEdit ? [{provide: SceneEditingService, useValue: {withCommittedEdit, error: () => null}}] : []),
    ]});
    const fixture = TestBed.createComponent(SceneRigidBodyInspector);
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    root.querySelector('details')!.open = true;
    const button = (label: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === label)!;
    const field = (label: string) => [...root.querySelectorAll('label')]
        .find(item => item.textContent.trim().startsWith(label))!.querySelector('input')!;
    const enter = async (label: string, value: string) => {
        const input = field(label);
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    return {snapshot, execute, fixture, root, button, field, enter};
}

it('adds and removes the last body through one scoped project edit each', async () => {
    const {fixture, root, snapshot, execute, button, field, enter} = await setup();
    await enter('Mass', '0');
    expect(button('Add Rigid Body').disabled).toBe(true);
    expect(root.textContent).toContain('Mass (kg) must be between 0.001 and 100000.');
    await enter('Mass', '3');
    field('Continuous collision').click();
    await fixture.whenStable();
    button('Add Rigid Body').click();
    await fixture.whenStable();
    expect(execute).toHaveBeenCalledExactlyOnceWith({
        type: 'set_project', project: {...project, rigid_body_scenes: [{
            scene_id: 'hall', gravity: [0, -9.81, 0],
            bodies: [{entity: crate.key, settings: {...rigidBodyDefaults, mass: 3, continuous_collision: true}}],
        }]},
    }, 3, 8);
    expect(button('Apply Rigid Body').disabled).toBe(true);
    button('Remove Rigid Body').click();
    await fixture.whenStable();
    expect(execute).toHaveBeenLastCalledWith({type: 'set_project', project: {...project, rigid_body_scenes: []}}, 3, 9);
    expect(snapshot().project.gameplay_settings).toEqual({weather: 'clear'});
});

it('keeps hinge-linked bodies, initial velocities, scene gravity and unrelated bodies', async () => {
    const settings = {...rigidBodyDefaults, initial_linear_velocity: [2, 0, 1] as const, initial_angular_velocity: [0, 1, 0] as const};
    const hall: RigidBodyScene = {scene_id: 'hall', gravity: [0, -8, 0], bodies: [
        {entity: crate.key, settings}, {entity: other.key, settings: {...rigidBodyDefaults, body_type: 'fixed'}},
    ], hinges: [{body1: crate.key, body2: other.key, local_anchor1: [0, 0, 0], local_anchor2: [0, 0, 0],
        local_axis: [0, 1, 0], limits: null, motor: null}]};
    const yard: RigidBodyScene = {scene_id: 'yard', gravity: [0, -3, 0], bodies: [{entity: 'ball', settings: rigidBodyDefaults}]};
    const {snapshot, root, fixture, execute, button, enter, field} = await setup([hall, yard]);
    expect(button('Remove Rigid Body').disabled).toBe(true);
    expect(root.textContent).toContain('used by a hinge');
    await enter('Friction', '0.9');
    snapshot.update(state => ({...state, revision: 9, project: {
        ...state.project, game_hud: 'hud.json',
        rigid_body_scenes: [{...hall, bodies: hall.bodies.map(body => ({...body, settings: {...body.settings}}))}, yard],
    }}));
    await fixture.whenStable();
    expect(field('Friction').value).toBe('0.9');
    button('Apply Rigid Body').click();
    await fixture.whenStable();
    expect(execute).toHaveBeenCalledExactlyOnceWith({
        type: 'set_project', project: {...project, game_hud: 'hud.json',
            rigid_body_scenes: [{...hall, bodies: [{entity: crate.key, settings: {...settings, friction: .9}}, hall.bodies[1]]}, yard]},
    }, 3, 9);
});

it('defaults a legacy box to Fixed, rejects Dynamic and blocks adding to a sensor', async () => {
    const entity: SceneEntity = {...crate, collider: {kind: 'box', half_extents: [.5, .5, .5], offset: [0, 0, 0]}};
    const {snapshot, root, fixture, execute, button} = await setup(undefined, entity);
    const select = root.querySelector('select')!;
    expect(select.value).toBe('fixed');
    expect(button('Add Rigid Body').disabled).toBe(false);
    select.value = 'dynamic';
    select.dispatchEvent(new Event('input', {bubbles: true}));
    await fixture.whenStable();
    expect(button('Add Rigid Body').disabled).toBe(true);
    expect(root.textContent).toContain('supports Fixed bodies only');
    snapshot.update(state => ({...state, document: {entities: [{...entity, collider: {
        kind: 'box', half_extents: [.5, .5, .5], offset: [0, 0, 0],
        interaction: {layers: 1, mask: 1, sensor: true},
    }}, other]}}));
    await fixture.whenStable();
    expect(button('Add Rigid Body').disabled).toBe(true);
    expect(root.textContent).toContain('Enable a solid collider');
    expect(execute).not.toHaveBeenCalled();
});

it('drops the edit when the selected object changes while settling the current edit', async () => {
    let resume!: () => void;
    const waiting = new Promise<void>(resolve => resume = resolve);
    const {snapshot, fixture, execute, button} = await setup(undefined, crate, async apply => {
        await waiting;
        await apply();
        return true;
    });
    button('Add Rigid Body').click();
    snapshot.update(state => ({...state, selection: [other.key]}));
    resume();
    await fixture.whenStable();
    expect(execute).not.toHaveBeenCalled();
    expect(button('Add Rigid Body').disabled).toBe(false);
});
