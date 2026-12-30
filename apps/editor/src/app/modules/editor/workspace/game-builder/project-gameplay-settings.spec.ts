import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EditorCommand, ProjectData} from '../../../../core/editor/editor.models';
import {ProjectGameplaySettings} from './project-gameplay-settings';

const settings = {actions: ['fire'], objects: ['hero', 'door'], save_id: 'world', save_version: 1, extra: {x: 1}};
const menu = 'd79f7901-5cdd-4510-a473-7129100afd47';

async function setup(raw: unknown = settings) {
    const project: ProjectData = {
        name: 'Meadow', startup_scene_id: 'hill', scenes: [{id: 'hill', asset_path: 'scenes/hill.json'}],
        schema_version: 1, fixed_hz: 60, max_catchup_steps: 3, behaviors: [], behavior_definitions: [],
        gameplay_module: 'project', gameplay_settings: raw,
    };
    const generation = signal(3);
    const snapshot = signal({project, mode: 'edit', revision: 6, transaction: null});
    const execute = vi.fn(async (command: EditorCommand, _generation: number, _revision: number) => {
        if (command.type === 'set_project') {
            snapshot.update(before => ({...before, project: command.project, revision: before.revision + 1}));
        }
        return snapshot();
    });
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {snapshot, execute, workspaceGeneration: generation,
        catalogueFiles: () => [{kind: 'ui_document', path: 'ui/menu.json', asset_id: menu}],
    }}]});
    const fixture = TestBed.createComponent(ProjectGameplaySettings);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const field = (label: string) => [...root.querySelectorAll('label')].find(item => item.textContent.trim().startsWith(label))!.control as
        HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement;
    const enter = async (label: string, value: string) => {
        const control = field(label);
        if (control instanceof HTMLSelectElement) {
            control.selectedIndex = [...control.options].findIndex(option => option.textContent === value);
        } else control.value = value;
        control.dispatchEvent(new Event('input', {bubbles: true}));
        control.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
    };
    const button = (text: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === text)!;
    return {fixture, root, generation, snapshot, execute, field, enter, button};
}

describe('Project gameplay authoring', () => {
    it('upgrades a checkpoint directly and rejects chained renames', async () => {
        const {fixture, button, enter, snapshot} = await setup();
        await enter('Save version', '3');
        button('Add rename').click();
        await fixture.whenStable();
        await enter('Earlier version', '1');
        await enter('Old key', 'coins');
        await enter('New key', 'coins');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('New key', 'gold');
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({save_id: 'world', save_version: 3,
            save_migrations: [{from_version: 1, rename_values: {coins: 'gold'}}]});
        expect(button('Apply gameplay').disabled).toBe(true);
    });

    it('previews feedback and spatial audio without letting disabled motion tracks replace the alternative', async () => {
        const {root} = await setup({...settings, runtime: ['flash'], events: ['impact', 'bell'], reduced_motion: true,
            effects: [
                {event: 'impact', tick: 0, motion: 'reduced', action: {kind: 'feedback', binding: 'flash', value: 2}},
                {event: 'impact', tick: 0, motion: 'full', action: {kind: 'feedback', binding: 'flash', value: 9}},
                {event: 'impact', tick: 0, action: {kind: 'audio', binding: 'bell'}},
            ]});
        const preview = root.querySelector('editor-gameplay-effect-timeline')!;
        expect(preview.textContent).toContain('Set widget value to 2');
        expect(preview.textContent).not.toContain('Set widget value to 9');
        expect(preview.textContent).toContain('Play at event position');
    });

    it('samples interrupted transitions and ignores duplicate material targets without extending the preview', async () => {
        const material = (tick: number, value: number) => ({event: 'restore', tick, action: {
            kind: 'material', entity: 'hero', parameter: 'saturation', value, duration_ticks: 10,
        }});
        const {root, fixture, button} = await setup({...settings, events: ['restore'],
            effects: [material(0, 0), material(5, 1), material(8, 1)]});
        const slider = root.querySelector<HTMLInputElement>('[aria-label="Preview tick"]')!;
        expect(slider.max).toBe('15');
        slider.value = '10';
        slider.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(root.textContent).toContain('Replaced');
        expect(root.textContent).toContain('Saturation 0.750');
        expect(root.textContent).toContain('Same target');
        expect(button('Apply gameplay').disabled).toBe(true);
    });

    it('scrubs a single event in chronological order without changing cue storage or dirtying gameplay', async () => {
        const effects = [
            {event: 'hit', tick: 6, action: {kind: 'visible', entity: 'hero', visible: false}},
            {event: 'hit', tick: 0, action: {kind: 'lens', degrees: -8, duration_ticks: 12}},
            {event: 'hit', tick: 0, action: {kind: 'material', entity: 'door', parameter: 'saturation', value: 0, duration_ticks: 12}},
            {event: 'cast', tick: 3, action: {kind: 'burst', count: 5, color: [1, 0, 0]}},
        ];
        const original = structuredClone(effects);
        const {fixture, root, snapshot, enter, execute, button} = await setup({...settings, events: ['hit', 'cast'], effects});
        const scrub = root.querySelector<HTMLInputElement>('[aria-label="Preview tick"]')!;
        const tracks = () => [...root.querySelectorAll<HTMLButtonElement>('.track')];
        expect(tracks().map(node => node.textContent.trim()[0])).toEqual(['2', '3', '1']);
        expect(scrub.max).toBe('12');
        scrub.value = '6';
        scrub.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(root.textContent).toContain('-2.00° FOV offset');
        expect(root.textContent).toContain('Saturation 0.500');
        expect(root.textContent).toContain('Hidden');
        expect(root.textContent).toContain('0.100 s');
        await enter('Preview event', 'cast');
        expect(scrub.value).toBe('0');
        expect(tracks()).toHaveLength(1);
        tracks()[0].click();
        await fixture.whenStable();
        expect(scrub.value).toBe('3');
        expect(root.textContent).toContain('Emit 5 particles');
        expect(button('Apply gameplay').disabled).toBe(true);
        expect(execute).not.toHaveBeenCalled();
        expect(snapshot().project.gameplay_settings).toMatchObject({effects: original});
    });

    it('samples the preview clock at project frequency and cancels frames on destruction', async () => {
        const {fixture, root, button} = await setup({...settings, events: ['hit'], effects: [
            {event: 'hit', tick: 0, action: {kind: 'lens', degrees: 8, duration_ticks: 60}},
        ]});
        let frame: FrameRequestCallback | undefined;
        const request = vi.spyOn(globalThis, 'requestAnimationFrame').mockImplementation(callback => {
            frame = callback;
            return 11;
        });
        const cancel = vi.spyOn(globalThis, 'cancelAnimationFrame').mockImplementation(() => {});
        try {
            button('Play preview').click();
            frame!(100);
            frame!(600);
            fixture.detectChanges();
            expect(root.textContent).toContain('30 / 60 ticks');
            expect(root.textContent).toContain('2.00° FOV offset');
            fixture.destroy();
            expect(cancel).toHaveBeenCalledWith(11);
        } finally {
            request.mockRestore();
            cancel.mockRestore();
        }
    });

    it('routes a gameplay action through the active screen and keeps the map on rename', async () => {
        const {enter, fixture, button, snapshot} = await setup({
            ...settings, screens: {inventory: menu}, actions: ['use', 'confirm'],
        });
        await enter('Source for use', 'confirm');
        await enter('Screen ID', 'items');
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({
            screens: {items: menu}, screen_actions: {items: {use: 'confirm'}},
        });
    });

    it('requires distinct actor and marker keys and applies a named entrance', async () => {
        const {fixture, enter, snapshot, button} = await setup();
        button('Add entrance').click();
        await fixture.whenStable();
        await enter('Destination scene', 'hill');
        await enter('Entrance ID', 'west');
        await enter('Arriving actor', 'hero');
        await enter('Arrival marker', 'hero');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Arrival marker', 'door');
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toEqual({...settings, entrances: [
            {scene: 'hill', name: 'west', actor: 'hero', marker: 'door'},
        ]});
    });

    it('edits typed variables and persistence without overlapping runtime keys', async () => {
        const variables = {old: {kind: 'text'}, lives: {kind: 'number'}, active: {kind: 'flag'}, home: {kind: 'position'}};
        const {fixture, root, snapshot, field, enter, button} = await setup({...settings, variables, runtime: ['speed']});
        expect([...root.querySelectorAll('legend')]).toHaveLength(4);
        for (const invalid of ['speed', 'home', '', 'bad key', 'x'.repeat(65)]) {
            await enter('Variable ID', invalid);
            expect(button('Apply gameplay').disabled).toBe(true);
        }
        await enter('Variable ID', 'hero.inventory');
        await enter('Variable type', 'Item list');
        field('Persistent').click();
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toEqual({...settings, runtime: ['speed'], variables: {
            'hero.inventory': {kind: 'items', persistent: true}, lives: {kind: 'number'}, active: {kind: 'flag'}, home: {kind: 'position'},
        }});
        expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
        button('Remove variable 1').click();
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({variables: {home: {kind: 'position'}}});
        expect(Object.keys((snapshot().project.gameplay_settings as {variables: object}).variables)).toHaveLength(3);
    });

    it('limits typed declarations to 32 and keeps unsupported variable schemas unchanged', async () => {
        const variables = Object.fromEntries(Array.from({length: 31}, (_, i) => ['v' + i, {kind: 'flag'}]));
        const {fixture, snapshot, button, execute} = await setup({...settings, variables});
        button('Add variable').click();
        await fixture.whenStable();
        expect(button('Add variable').disabled).toBe(true);
        button('Reset to project').click();
        await fixture.whenStable();
        snapshot.update(s => ({...s, project: {...s.project, gameplay_settings: {variables: {v: {kind: 'unknown'}}}}}));
        await fixture.whenStable();
        expect(button('Add variable')).toBeUndefined();
        expect(execute).not.toHaveBeenCalled();
    });

    it('imports a portable effect draft and validates repeating cues and motion alternatives', async () => {
        const {fixture, snapshot, root, field, button, enter} = await setup({...settings, events: ['spark', 'stop']});
        const file = root.querySelector<HTMLInputElement>('input[type=file]')!;
        const action = {kind: 'burst', count: 2, color: [1, 1, 0]};
        const data = {schema_version: 1, effects: [{event: 'spark', tick: 0, action}]};
        Object.defineProperty(file, 'files', {value: [{size: 180, text: async () => JSON.stringify(data)}]});
        file.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).not.toHaveProperty('effects');
        await enter('Repeat interval', '12');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Cancel pending', 'stop');
        await enter('Motion preference', 'Reduced motion only');
        field('Reduced motion').click();
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({reduced_motion: true,
            effects: [{event: 'spark', tick: 0, action, motion: 'reduced', repeat_ticks: 12, cancel_event: 'stop'}]});
    });

    it('edits a lens pulse without requiring a scene object', async () => {
        const {fixture, snapshot, button, enter} = await setup({...settings, events: ['impact'], objects: []});
        button('Add cue').click();
        await fixture.whenStable();
        await enter('Effect', 'Camera FOV pulse');
        await enter('Recovery in ticks', '12');
        await enter('Field of view change in degrees', '-50');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Field of view change in degrees', '-6');
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({effects: [
            {event: 'impact', tick: 0, action: {kind: 'lens', degrees: -6, duration_ticks: 12}},
        ]});
    });

    it('adds event effects and a named UI screen, checking references and value limits', async () => {
        const {fixture, root, snapshot, button, enter} = await setup({...settings, events: ['hit']});
        button('Add cue').click();
        button('Add screen').click();
        await fixture.whenStable();
        await enter('Screen ID', 'inventory');
        await enter('UI document', 'ui/menu.json');
        await enter('Tick', '65536');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Tick', '8');
        await enter('Effect', 'Material transition');
        await enter('Target value', '2');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Target value', '0.5');
        await enter('Duration in ticks', '60');
        await enter('Object', 'door');
        await enter('Events', 'missing');
        expect(button('Apply gameplay').disabled).toBe(true);
        await enter('Events', 'hit');
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toEqual({
            ...settings, events: ['hit'], screens: {inventory: menu},
            effects: [{event: 'hit', tick: 8, action: {kind: 'material', parameter: 'saturation', entity: 'door', value: 0.5, duration_ticks: 60}}],
        });
        expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
        button('Remove cue 1').click();
        button('Remove screen 1').click();
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).toMatchObject({screens: {}, effects: []});
    });

    it('commits one revision-checked edit and preserves unrelated values and settings', async () => {
        const {fixture, root, field, enter, button, execute, snapshot} = await setup();
        field('Enable targeting').click();
        await fixture.whenStable();
        field('Use screen center').click();
        await enter('Maximum distance', '25.5');
        await enter('Collision layer mask', '2');
        await enter('Exclude object', 'hero');
        await enter('Runtime values', 'hp\nspeed.x');
        await enter('Events', 'cast-start\n  landing_2\n');
        snapshot.update(before => ({...before, revision: 8, project: {...before.project, name: 'Beach'}}));
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'set_project', project: expect.objectContaining({
            name: 'Beach', gameplay_settings: {
                ...settings, runtime: ['hp', 'speed.x'], events: ['cast-start', 'landing_2'],
                targeting: {center: true, distance: 25.5, mask: 2, exclude: 'hero'},
            },
        })}, 3, 8);
        expect(button('Apply gameplay').disabled).toBe(true);
        expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
        field('Enable targeting').click();
        await fixture.whenStable();
        button('Apply gameplay').click();
        await fixture.whenStable();
        expect(snapshot().project.gameplay_settings).not.toHaveProperty('targeting');
    });

    it('checks IDs, upper bounds, numeric ranges and workspace resets', async () => {
        const {fixture, enter, field, generation, button} = await setup();
        field('Enable targeting').click();
        await fixture.whenStable();
        const blocked = () => button('Apply gameplay').disabled;
        for (const invalid of ['1.5', '0', '4294967296']) {
            await enter('Collision layer mask', invalid);
            expect(blocked()).toBe(true);
        }
        await enter('Collision layer mask', '4294967295');
        for (const invalid of ['0', '1e-100', 'NaN', '100001']) {
            await enter('Maximum distance', invalid);
            expect(blocked()).toBe(true);
        }
        await enter('Maximum distance', '100000');
        for (const invalid of ['é', 'id\nid', 'v'.repeat(65), Array.from({length: 65}, (_, i) => 'e' + i).join('\n')]) {
            await enter('Events', invalid);
            expect(blocked()).toBe(true);
        }
        await enter('Events', 'x'.repeat(64));
        expect(blocked()).toBe(false);
        generation.set(7);
        await fixture.whenStable();
        expect(field('Events').value).toBe('');
        expect(blocked()).toBe(true);
    });

    it('protects concurrent edits and incompatible input', async () => {
        const {fixture, snapshot, enter, field, button, execute} = await setup();
        await enter('Runtime values', 'life');
        snapshot.update(s => ({...s, project: {...s.project, gameplay_settings: {runtime: ['speed']}}}));
        await fixture.whenStable();
        expect(field('Runtime values').value).toBe('life');
        expect(button('Apply gameplay').disabled).toBe(true);
        button('Reset to project').click();
        await fixture.whenStable();
        expect(field('Runtime values').value).toBe('speed');
        snapshot.update(s => ({...s, project: {...s.project, gameplay_settings: {events: [false]}}}));
        await fixture.whenStable();
        expect(button('Apply gameplay')).toBeUndefined();
        expect(execute).not.toHaveBeenCalled();
    });
});
