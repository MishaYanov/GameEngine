import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {EditorCommand, ProjectData, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {DEFAULT_PARTICLE_EMITTER} from '../../../../core/editor/particle-emitter.models';
import {validEnvironmentLibrary} from '../../../../core/editor/environment-profiles.models';
import {environmentFromDraft, newEnvironmentDraft} from './environment-profile-draft';
import {EnvironmentProfiles} from './environment-profiles';

const projectFixture: ProjectData = {schema_version: 3, name: 'Weather world', startup_scene_id: 'west', fixed_hz: 30,
    max_catchup_steps: 8, behaviors: [], behavior_definitions: [],
    scenes: [{id: 'west', asset_path: 'scenes/west.json'}, {id: 'east', asset_path: 'scenes/east.json'}],
    sequences: {instances: [{id: 'west-drip', scene_id: 'west', sequence_id: 'drip'},
        {id: 'east-drip', scene_id: 'east', sequence_id: 'drip'}]},
};

async function setup() {
    const project = signal(projectFixture);
    const revision = signal(12);
    const scene = signal('west');
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type === 'set_project') project.set(command.project);
        revision.update(value => value + 1);
    });
    const entity: SceneEntity = {key: 'precipitation', name: 'Rain emitter', model_path: '__no_mesh__', renderable: false,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        particle_emitter: {id: 'rain', enabled: true, settings: DEFAULT_PARTICLE_EMITTER}};
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        workspaceGeneration: () => 3, execute, snapshot: () => ({project: project(), mode: 'edit', revision: revision(),
            active_scene_id: scene(), document: {lights: [{key: 'sun', name: 'Sun', kind: 'directional'},
                {key: 'point', name: 'Point light', kind: 'point'}], entities: [entity, {...entity, key: 'disabled', active: false}]},
        }),
    }}]});
    const fixture = TestBed.createComponent(EnvironmentProfiles);
    const root: HTMLElement = fixture.nativeElement;
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
    const field = (label: string) => [...root.querySelectorAll('label')].find(node => node.firstChild?.textContent?.trim() === label)
        ?.querySelector('input') ?? null;
    const write = async (label: string, value: string) => {
        const target = field(label);
        if (!target) throw new Error(`Missing ${label}`);
        target.value = value;
        target.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    const pick = async (label: string, title: string, other?: string) => {
        const picker = [...root.querySelectorAll('editor-search-picker')]
            .find(element => element.querySelector('label')?.textContent.trim() === label)!;
        picker.querySelector('input')!.click();
        await fixture.whenStable();
        const options = [...picker.querySelectorAll<HTMLElement>('[role="option"]')];
        if (other) expect(options.some(option => option.textContent.includes(other))).toBe(false);
        options.find(option => option.textContent.includes(title))!.click();
        await fixture.whenStable();
    };
    return {project, revision, scene, execute, fixture, root, button, field, write, pick};
}

it('commits ordered weather keys, scene membership, and scene-local cue bindings through SetProject', async () => {
    const editor = await setup();
    expect(editor.field('Cycle duration (ticks)')?.value).toBe('1800');
    await editor.write('Profile ID', 'dawn-rain');
    await editor.write('Cycle duration (ticks)', '120');
    await editor.write('Starting phase (ticks)', '8');
    await editor.pick('Add member scene', 'east');
    await editor.pick('Directional sun', 'Sun', 'Point light');
    await editor.pick('Precipitation emitter', 'Rain emitter', 'disabled');
    editor.button('Add Keyframe').click();
    await editor.fixture.whenStable();
    await editor.write('Keyframe tick', '0');
    expect(editor.button('Apply Environment Profile').disabled).toBe(true);
    expect(editor.root.textContent).toContain('distinct, increasing keyframe ticks');
    await editor.write('Keyframe tick', '40');
    await editor.write('Fog density', '0.08');
    await editor.write('Precipitation scale', '0.7');
    await editor.write('Wet surface intensity', '1');
    await editor.write('Cue slot ID (optional)', 'first-rain');
    await editor.pick('Sequence for cue first-rain', 'west-drip', 'east-drip');
    editor.button('Apply Environment Profile').click();
    await editor.fixture.whenStable();
    expect(editor.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project', project: expect.objectContaining({
        name: 'Weather world', sequences: projectFixture.sequences, environment: {profiles: [expect.objectContaining({
            id: 'dawn-rain', schema_version: 1, duration_ticks: 120, start_phase_ticks: 8,
            members: [{scene_id: 'west', sun: 'sun', precipitation: 'precipitation', cue_bindings: {'first-rain': 'west-drip'}},
                {scene_id: 'east'}],
            keyframes: [expect.objectContaining({tick: 0}), {tick: 40, cue_slot: 'first-rain', values: expect.objectContaining({
                fog_density: 0.08, precipitation_scale: 0.7, wet_intensity: 1,
            })}],
        })]},
    })}, 3, 12);
    expect(editor.field('Profile ID')?.readOnly).toBe(true);
    expect(editor.root.textContent).toContain('Environment profile applied.');

    editor.button('Remove Environment Profile').click();
    await editor.fixture.whenStable();
    editor.button('Discard Profile Draft').click();
    await editor.fixture.whenStable();
    expect(editor.project().environment?.profiles?.length).toBe(1);
    editor.button('Remove Environment Profile').click();
    await editor.fixture.whenStable();
    editor.button('Apply Environment Profile').click();
    await editor.fixture.whenStable();
    expect(editor.project().environment?.profiles).toEqual([]);
});

it('preserves a new profile draft across unrelated snapshot updates and resets on a scene switch', async () => {
    const editor = await setup();
    await editor.write('Profile ID', 'draft-weather');
    editor.project.update(project => ({...project, name: 'Renamed project'}));
    editor.revision.set(13);
    await editor.fixture.whenStable();
    expect(editor.field('Profile ID')?.value).toBe('draft-weather');
    editor.scene.set('east');
    await editor.fixture.whenStable();
    expect(editor.field('Profile ID')?.value).toBe('environment-1');
});

it('validates maximum tick bounds, f32 sun values and cross-scene cues at the data boundary', () => {
    const draft = newEnvironmentDraft('weather', 'west', 30);
    draft.duration = '4294967295';
    draft.phase = '4294967294';
    draft.keyframes[0].cueSlot = 'rain';
    const project = {profiles: [environmentFromDraft(draft)]};
    const scenes = new Set(['west', 'east']);
    const instances = projectFixture.sequences?.instances ?? [];
    expect(validEnvironmentLibrary({}, scenes, instances)).toBe(true);
    expect(validEnvironmentLibrary(project, scenes, instances)).toBe(true);
    expect(validEnvironmentLibrary({profiles: [project.profiles[0], {...project.profiles[0], id: 'other'}]}, scenes, instances)).toBe(false);
    expect(validEnvironmentLibrary({profiles: [{...project.profiles[0], members: [{scene_id: 'west', cue_bindings: {rain: 'east-drip'}}]}]},
        scenes, instances)).toBe(false);
    draft.duration = '4294967296';
    expect(() => environmentFromDraft(draft)).toThrow('whole starting phase');
    draft.duration = '4294967295';
    draft.keyframes[0].vectors.sun_direction = {x: '1e-80', y: '0', z: '0'};
    expect(() => environmentFromDraft(draft)).toThrow('Sun direction');
});
