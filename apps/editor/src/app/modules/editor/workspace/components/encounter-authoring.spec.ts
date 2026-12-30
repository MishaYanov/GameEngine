import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {defaultMachine, machineError, type MachineDefinition} from '../../../../core/editor/state-machine.models';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';
import type {ComponentTarget} from './component-draft';
import {detectsActor, encounterTable} from './encounter-authoring';
import {EncounterPresets} from './encounter-presets';
import {MachineEditor} from './machine-editor';

const scope = 'test-encounter-presets';
const encounterKey = 'game-engine.encounter.v1.' + scope;
const patrolKey = 'game-engine.patrol.v1.' + scope;
const sphere = {kind: 'sphere', radius: 1, offset: [0, 0, 0]} as const;
const sensor: ComponentTarget = {key: 'area', name: 'Zone', collider: {...sphere,
    interaction: {sensor: true, layers: 2 ** 31, mask: 8}}};
const actor: ComponentTarget = {key: 'player', name: 'Hero', collider: {...sphere,
    interaction: {sensor: false, layers: 8, mask: 2 ** 31}}, player_controller: {enabled: true, id: 'controls',
        settings: {local: true, input: {kind: 'project_default'}, space: 'world'}}};
const gate = {key: 'barrier', name: 'Door', model_path: 'door.glb', collider: sphere};

describe('Encounter authoring', () => {
    beforeEach(() => {
        TestBed.configureTestingModule({providers: [{provide: WORKSPACE_LAYOUT_SCOPE, useValue: signal(scope)}]});
    });
    afterEach(() => {
        localStorage.removeItem(encounterKey);
        localStorage.removeItem(patrolKey);
    });

    it('honours active colliders, reciprocal masks and project layer rules', () => {
        const policy = {layers: [], ignored_pairs: []};
        expect(detectsActor(sensor, actor, policy)).toBe(true);
        expect(detectsActor(sensor, actor, {...policy, ignored_pairs: [[3,31]]})).toBe(false);
        expect(detectsActor(sensor, {...actor, active: false}, policy)).toBe(false);
        expect(detectsActor(sensor, {...actor, collider: {...sphere, interaction: {sensor: false, layers: 8, mask: 0}}}, policy)).toBe(false);
    });

    it('keeps reveal encounters visual, runs once by default and validates timer limits', () => {
        const settings = {response: 'show', action: '', delay: '0', duration: '0'};
        const machine = encounterTable(sensor.key, actor.key, gate.key, settings);
        expect(machineError(machine)).toBeNull();
        expect(machine).toMatchObject({
            inputs: [{sensor: sensor.key, actor: actor.key, signal: 'activated'}],
            states: [
                {on_enter: [{kind: 'set_visible', visible: false}], transitions: [{next: 'active'}]},
                {on_enter: [{kind: 'set_visible', visible: true}], transitions: []},
            ],
        });
        for (const delay of ['1.1', '-1', '1000001', '']) {
            expect(encounterTable(sensor.key, actor.key, gate.key, {...settings, delay})).toContain('tick');
        }
    });

    it('previews a gated local action, saves settings without IDs and stages one complete table', async () => {
        const fixture = TestBed.createComponent(MachineEditor);
        const changes: MachineDefinition[] = [];
        fixture.componentInstance.changed.subscribe(value => changes.push(value));
        fixture.componentRef.setInput('value', defaultMachine());
        fixture.componentRef.setInput('fixedHz', 60);
        fixture.componentRef.setInput('entities', [sensor, actor, gate]);
        fixture.componentRef.setInput('gameActions', ['interact']);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const panel = root.querySelector('editor-encounter-authoring')!;
        const click = async (text: string) => {
            [...panel.querySelectorAll('button')].find(b => b.textContent.trim() === text)!.click();
            await fixture.whenStable();
        };
        await click('Build encounter');
        for (const picker of panel.querySelectorAll('editor-search-picker')) {
            picker.querySelector('input')!.click();
            await fixture.whenStable();
            picker.querySelector<HTMLElement>('[role=option]')!.click();
            await fixture.whenStable();
        }
        const choice = panel.querySelector('select')!;
        choice.value = 'interact';
        choice.dispatchEvent(new Event('change'));
        const [delay, duration] = panel.querySelectorAll<HTMLInputElement>('input[inputmode=numeric]');
        delay.value = '12';
        duration.value = '60';
        delay.dispatchEvent(new Event('input'));
        duration.dispatchEvent(new Event('input'));
        const details = panel.querySelector('details')!;
        details.open = true;
        details.dispatchEvent(new Event('toggle'));
        await fixture.whenStable();
        const name = panel.querySelector<HTMLInputElement>('input[maxlength="64"]')!;
        name.value = 'Hold gate';
        name.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Save preset');
        expect(JSON.parse(localStorage.getItem(encounterKey)!)).toEqual([{name: 'Hold gate',
            parameters: {action: 'interact', response: 'open', delay: '12', duration: '60'}}]);
        duration.value = '999';
        duration.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Load Hold gate');
        expect(duration.value).toBe('60');
        expect(changes).toEqual([]);
        expect((await axe.run(panel, {rules: {'color-contrast': {enabled: false}}})).violations.map(item => item.id)).toEqual([]);
        await click('Replace draft with encounter');
        expect(changes).toHaveLength(1);
        expect(machineError(changes[0])).toBeNull();
        expect(changes[0]).toMatchObject({
            inputs: [{sensor: 'area', actor: 'player', action: 'interact'}],
            states: [
                {id: 'armed', transitions: [{next: 'waiting'}]},
                {id: 'waiting', transitions: [{when: {ticks: 12}, next: 'active'}]},
                {id: 'active', on_enter: [{kind: 'set_visible', entity: 'barrier', visible: false},
                    {kind: 'set_collision_enabled', entity: 'barrier', enabled: false}], transitions: [{when: {ticks: 60}, next: 'armed'}]},
            ],
        });
    });

    it('loads patrol parameters alone and prevents stale updates from overwriting changed presets', async () => {
        const parameters = {arrival: '0.5', wait: '2', pause: '4'};
        const original = JSON.stringify([{name: 'Guard', parameters}]);
        localStorage.setItem(patrolKey, original);
        const fixture = TestBed.createComponent(EncounterPresets);
        fixture.componentRef.setInput('kind', 'patrol');
        fixture.componentRef.setInput('parameters', parameters);
        fixture.componentRef.setInput('canSave', true);
        const loaded = vi.fn();
        fixture.componentInstance.patrol.subscribe(loaded);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const details = root.querySelector('details')!;
        details.open = true;
        details.dispatchEvent(new Event('toggle'));
        await fixture.whenStable();
        const [replace, load] = root.querySelectorAll('button');
        load.click();
        await fixture.whenStable();
        expect(loaded).toHaveBeenCalledWith(parameters);
        localStorage.setItem(patrolKey, '[]');
        replace.click();
        await fixture.whenStable();
        expect(root.textContent).toContain('changed elsewhere');
        expect(localStorage.getItem(patrolKey)).toBe('[]');
    });
});
