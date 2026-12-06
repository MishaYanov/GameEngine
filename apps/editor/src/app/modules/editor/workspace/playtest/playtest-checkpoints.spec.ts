import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {EditorCommand, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {PlaytestCheckpoints} from './playtest-checkpoints';

it('writes and clears a normal scene checkpoint binding with an active sensor and current revision', async () => {
    const sensor: SceneEntity = {key: 'gate', name: 'Gate sensor', model_path: '__no_mesh__', renderable: false,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        collider: {kind: 'box', half_extents: [1, 1, 1], offset: [0, 0, 0], interaction: {sensor: true, mask: 1, layers: 1}}};
    const entities = [sensor, {...sensor, key: 'disabled', name: 'Disabled sensor', collision_enabled: false},
        {...sensor, key: 'solid', name: 'Solid gate', collider: {...sensor.collider!, interaction: undefined}},
        {...sensor, key: 'parent', name: 'Inactive parent', active: false},
        {...sensor, key: 'child', name: 'Inactive child sensor', parent: 'parent'}];
    const revision = signal(8);
    const bindings = signal<Record<string, string>>({playtest_checkpoint_bridge: 'gate'});
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type !== 'set_scene_binding') return;
        const {target, name} = command;
        const updated = {...bindings()};
        if (target.kind === 'clear') delete updated[name];
        else updated[name] = target.key;
        bindings.set(updated);
        revision.update(value => value + 1);
    });
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        workspaceGeneration: () => 4, execute,
        snapshot: () => ({active_scene_id: 'main', revision: revision(), mode: 'edit', document: {entities, bindings: bindings()}}),
    }}]});
    const fixture = TestBed.createComponent(PlaytestCheckpoints);
    fixture.componentRef.setInput('editable', true);
    const root: HTMLElement = fixture.nativeElement;
    await fixture.whenStable();
    const input = [...root.querySelectorAll('label')].find(item => item.textContent.trim() === 'Checkpoint name')!.querySelector('input')!;
    const add = [...root.querySelectorAll('button')].find(button => button.textContent.trim() === 'Add Checkpoint')!;
    const enter = async (name: string) => {
        input.value = name;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    root.querySelector<HTMLInputElement>('[role="combobox"]')!.click();
    await fixture.whenStable();
    const options = [...root.querySelectorAll<HTMLElement>('[role="option"]')];
    expect(options).toHaveLength(1);
    expect(options[0].textContent).toContain('Gate sensor');
    options[0].click();
    await enter('bridge');
    expect(add.disabled).toBe(true);
    await enter('../invalid');
    expect(add.disabled).toBe(true);
    await enter('tower');
    add.click();
    await fixture.whenStable();
    expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_binding', scene_id: 'main', name: 'playtest_checkpoint_tower',
        target: {kind: 'assign_new', key: 'gate'},
    }, 4, 8);
    root.querySelector<HTMLButtonElement>('button[aria-label="Remove checkpoint tower"]')!.click();
    await fixture.whenStable();
    expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_binding', scene_id: 'main', name: 'playtest_checkpoint_tower',
        target: {kind: 'clear'},
    }, 4, 9);
    expect(bindings()).toEqual({playtest_checkpoint_bridge: 'gate'});
});
