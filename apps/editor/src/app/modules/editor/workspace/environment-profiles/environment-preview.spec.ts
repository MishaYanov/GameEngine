import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EnvironmentPreview as Sample, EnvironmentPreviewRequest} from '../../../../core/editor/environment-profiles.models';
import {environmentFromDraft, newEnvironmentDraft} from './environment-profile-draft';
import {EnvironmentPreview} from './environment-preview';

const profile = environmentFromDraft(newEnvironmentDraft('weather', 'west', 60));
const base = {scene_id: 'west', expected_generation: 17, expected_revision: 9};

function sample(phase: number): Sample {
    return {profile_id: 'weather', phase_ticks: phase, values: profile.keyframes[0].values, sun: null, precipitation: null};
}

async function setup() {
    const context = signal({mode: 'edit', active_scene_id: 'west', revision: 9});
    const previewEnvironment = vi.fn<(request: EnvironmentPreviewRequest, generation: number) => Promise<Sample | null>>()
        .mockImplementation(async request => request.phase_ticks === null ? null : sample(request.phase_ticks));
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        workspaceGeneration: () => 2, capabilities: () => ({environment_profiles: true}), previewEnvironment,
        authoringScope: async () => ({nativeGeneration: 17, revision: context().revision}),
        snapshot: () => ({...context(), project: {environment: {profiles: [profile]}}}),
    }}]});
    const fixture = TestBed.createComponent(EnvironmentPreview);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
    const set = async (value: string) => {
        const input = root.querySelector('input')!;
        input.value = value;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    return {context, fixture, root, previewEnvironment, button, set};
}

it('previews a real scoped phase and restores authored values with null', async () => {
    const preview = await setup();
    await preview.set('3600');
    expect(preview.button('Preview Environment').disabled).toBe(true);
    await preview.set('45');
    preview.button('Preview Environment').click();
    await preview.fixture.whenStable();
    expect(preview.previewEnvironment).toHaveBeenCalledExactlyOnceWith({...base, phase_ticks: 45}, 2);
    expect(preview.root.textContent).toContain('Preview paused at tick 45');
    preview.button('Restore Authored Environment').click();
    await preview.fixture.whenStable();
    expect(preview.previewEnvironment).toHaveBeenLastCalledWith({...base, phase_ticks: null}, 2);
    expect(preview.root.querySelector('[role="status"]')).toBeNull();
    preview.fixture.destroy();
    expect(preview.previewEnvironment).toHaveBeenCalledTimes(2);
});

it('ignores a late phase after a scene switch and permits the new scoped preview', async () => {
    const preview = await setup();
    let resolve!: (value: Sample) => void;
    preview.previewEnvironment.mockReturnValueOnce(new Promise(response => { resolve = response; }));
    preview.button('Preview Environment').click();
    await preview.fixture.whenStable();
    preview.context.set({mode: 'edit', active_scene_id: 'east', revision: 10});
    await preview.fixture.whenStable();
    resolve(sample(0));
    await preview.fixture.whenStable();
    expect(preview.root.querySelector('details')).toBeNull();
    preview.context.set({mode: 'edit', active_scene_id: 'west', revision: 11});
    await preview.fixture.whenStable();
    expect(preview.button('Restore Authored Environment').disabled).toBe(true);
    preview.button('Preview Environment').click();
    await preview.fixture.whenStable();
    expect(preview.previewEnvironment).toHaveBeenLastCalledWith({...base, expected_revision: 11, phase_ticks: 0}, 2);
    preview.fixture.destroy();
    expect(preview.previewEnvironment).toHaveBeenLastCalledWith({...base, expected_revision: 11, phase_ticks: null}, 2);
    expect(preview.previewEnvironment).toHaveBeenCalledTimes(3);
});

it('restores through the same scope if the panel closes while the native preview is in flight', async () => {
    const preview = await setup();
    let resolve!: (value: Sample) => void;
    preview.previewEnvironment.mockReturnValueOnce(new Promise(response => { resolve = response; }));
    preview.button('Preview Environment').click();
    await preview.fixture.whenStable();
    preview.fixture.destroy();
    expect(preview.previewEnvironment.mock.calls).toEqual([[{...base, phase_ticks: 0}, 2], [{...base, phase_ticks: null}, 2]]);
    resolve(sample(0));
});
