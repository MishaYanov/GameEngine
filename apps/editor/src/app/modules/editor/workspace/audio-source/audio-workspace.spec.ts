import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {ComponentRecord} from '../../../../core/editor/editor-components';
import {validAudioSourceSettings} from '../../../../core/editor/audio-source.models';
import {componentDraft, componentFromDraft} from '../components/component-draft';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {AnimationWorkspaceService} from '../animation/animation-workspace.service';
import {ComponentWorkspaceSession} from '../components/component-workspace-session';
import type {InspectorSubject} from '../inspector-panel/inspector-subject';
import {PropPreviewService} from '../prop-workspace/prop-preview.service';
import {PropWorkspaceService} from '../prop-workspace/prop-workspace.service';
import {SceneEditingService} from '../scene-editing.service';
import {WorkspaceViewService} from '../scene-viewport/workspace-view.service';
import {ScopedPaneRequests} from '../scoped-pane-request';
import {WorkspaceDraftReview} from '../workspace-draft-review';
import {AudioAuditionService} from './audio-audition.service';
import {AudioWorkspace} from './audio-workspace';

const clip = 'c2a281ca-df03-4431-a23b-2a1e982293ae';
const sceneSubject: InspectorSubject = {
    address: {kind: 'scene', scene: 'courtyard', object: 'guard'},
    scope: {workspaceGeneration: 1, nativeGeneration: 23, revision: 6},
    contentRevision: 4,
    access: 'scene-edit',
};
const propSubject: InspectorSubject = {
    ...sceneSubject, access: 'prop-edit',
    address: {kind: 'prop', draftId: 'guard-prop', sourceObject: 'guard'},
};
const music: ComponentRecord = {schema_version: 1, id: 'background-audio', enabled: true, data: {
    kind: 'audio_source', settings: {
        clip: {asset: clip}, gain: .5, loop: false, playback: 'on_event', bus: 'music',
        spatial: {mode: 'spatial', near: 1, far: 12},
        event: {kind: 'animation_marker', clip: 'movement', marker: 'step-left'},
    },
}};
const effects: ComponentRecord = {schema_version: 1, id: 'effects-audio', enabled: true, data: {
    kind: 'audio_source', settings: {
        clip: null, gain: 1, loop: false, playback: 'on_scene_enter', bus: 'effects',
    },
}};

function setup() {
    const workspaceGeneration = signal(1);
    const playing = signal(false);
    const snapshot = signal({active_scene_id: 'courtyard', mode: 'edit', transaction: null, revision: 6, scene_revision: 4});
    const selected = signal({key: 'guard', name: 'Guard', component_views: [music, effects]});
    const propSelection = signal({key: 'guard', name: 'Guard Prop', components: [music, effects]});
    const execute = vi.fn(async () => snapshot());
    const activeViewKind = signal('scene-viewport');
    const selectView = vi.fn((view: string) => activeViewKind.set(view));
    const openMarker = vi.fn(async () => true);
    const editComponent = vi.fn(async () => true);
    const audition = {isPlaying: vi.fn(() => false), play: vi.fn(), stop: vi.fn()};
    TestBed.configureTestingModule({providers: [
        ComponentWorkspaceSession, ScopedPaneRequests, WorkspaceDraftReview,
        {provide: EditorService, useValue: {workspaceGeneration, snapshot, playing, execute, busy: signal(false),
            modelAssets: signal([{asset_id: clip, path: 'audio/steps.wav', name: 'Steps', kind: 'audio_clip'}]),
            authoredClipCatalogVersion: signal(0), listAuthoredClips: async () => [],
            openAuthoredClip: async () => ({asset: {asset_id: 'movement'}, clip: {markers: []}}),
        }},
        {provide: ViewportEditorService, useValue: {state: signal({workspace_generation: 23})}},
        {provide: SceneEditingService, useValue: {selectedEntity: selected, editable: signal(true),
            withCommittedEdit: async (action: () => Promise<void>) => { await action(); return true; }}},
        {provide: WorkspaceViewService, useValue: {activeViewKind, selectView, audioView: () => activeViewKind() === 'audio-workspace'}},
        {provide: PropWorkspaceService, useValue: {inspectorSubject: signal(propSubject), selectedObject: propSelection,
            canEditDraft: signal(true), editComponent}},
        {provide: PropPreviewService, useValue: {ready: signal(true),
            currentState: signal({selection: 'guard', workspace_generation: 23, token: 'preview-guard'})}},
        {provide: AnimationWorkspaceService, useValue: {openScoped: openMarker}},
        {provide: AudioAuditionService, useValue: audition},
    ]});
    return {session: TestBed.inject(ComponentWorkspaceSession), reviews: TestBed.inject(WorkspaceDraftReview),
        selectView, selected, playing, openMarker, editComponent, execute, audition};
}

describe('Audio workspace', () => {
    it('round-trips a named project event and rejects invalid event names', () => {
        const draft = componentDraft('audio_source', effects.id, 'guard', effects);
        draft.audioSource.playback = 'on_event';
        draft.audioSource.eventKind = 'project_event';
        draft.audioSource.projectEvent = 'foot.rock';
        const build = () => componentFromDraft(draft, {
            kind: 'box', half_extents: [1, 1, 1], offset: [0, 0, 0],
        }, [], []);
        const saved = build();
        if (saved.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        expect(validAudioSourceSettings(saved.data.settings)).toBe(true);
        expect(saved.data.settings.event).toEqual({kind: 'project_event', name: 'foot.rock'});
        expect(componentDraft('audio_source', effects.id, 'guard', saved).audioSource.projectEvent).toBe('foot.rock');
        expect(saved.data.settings).not.toHaveProperty('pitch_variation_cents');
        expect(saved.data.settings).not.toHaveProperty('gain_reduction_percent');
        draft.audioSource.projectEvent = 'bad name';
        expect(build).toThrow('project event name');
    });

    it('round-trips bounded project event variations', () => {
        const draft = componentDraft('audio_source', effects.id, 'guard', effects);
        Object.assign(draft.audioSource, {
            playback: 'on_event', eventKind: 'project_event', projectEvent: 'foot.rock',
            pitchVariationCents: '200', gainReductionPercent: '25',
        });
        const build = () => componentFromDraft(draft, {
            kind: 'box', half_extents: [1, 1, 1], offset: [0, 0, 0],
        }, [], []);
        const saved = build();
        if (saved.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        const settings = saved.data.settings;
        expect(settings).toMatchObject({pitch_variation_cents: 200, gain_reduction_percent: 25});
        expect(validAudioSourceSettings(settings)).toBe(true);
        expect(componentDraft('audio_source', effects.id, 'guard', saved).audioSource)
            .toMatchObject({pitchVariationCents: '200', gainReductionPercent: '25'});
        expect(validAudioSourceSettings({...settings, pitch_variation_cents: 201})).toBe(false);
        expect(validAudioSourceSettings({...settings, gain_reduction_percent: 5.1})).toBe(false);
        expect(validAudioSourceSettings({...settings, event: {kind: 'gameplay_signal', signal: 'jumped'}})).toBe(false);
        draft.audioSource.gainReductionPercent = '101';
        expect(build).toThrow('Gain reduction');
        draft.audioSource.gainReductionPercent = '1';
        draft.audioSource.pitchVariationCents = '-2';
        expect(build).toThrow('Pitch variation');
        draft.audioSource.eventKind = 'gameplay_signal';
        const changed = build();
        if (changed.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        expect(changed.data.settings).not.toHaveProperty('pitch_variation_cents');
        expect(changed.data.settings).not.toHaveProperty('gain_reduction_percent');
    });

    it('keeps stop names and fades only for looping project events', () => {
        const draft = componentDraft('audio_source', effects.id, 'guard', effects);
        Object.assign(draft.audioSource, {playback: 'on_event', loop: true, eventKind: 'project_event',
            projectEvent: 'wind.start', stopEvent: 'wind.stop', fadeInMs: '240', fadeOutMs: '550', pitchVariationCents: '45'});
        const build = () => componentFromDraft(draft, {
            kind: 'box', half_extents: [1, 1, 1], offset: [0, 0, 0],
        }, [], []);
        const saved = build();
        if (saved.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        const settings = saved.data.settings;
        expect(validAudioSourceSettings(settings)).toBe(true);
        expect(settings).toMatchObject({loop: true, stop_event: 'wind.stop', fade_in_ms: 240, fade_out_ms: 550});
        expect(settings).not.toHaveProperty('pitch_variation_cents');
        expect(componentDraft('audio_source', effects.id, 'guard', saved).audioSource)
            .toMatchObject({stopEvent: 'wind.stop', fadeInMs: '240', fadeOutMs: '550'});
        expect(validAudioSourceSettings({...settings, loop: false})).toBe(false);
        expect(validAudioSourceSettings({...settings, fade_out_ms: 10001})).toBe(false);
        draft.audioSource.stopEvent = 'wind.start';
        expect(build).toThrow('distinct stop event');
        draft.audioSource.loop = false;
        const single = build();
        if (single.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        expect(single.data.settings).not.toHaveProperty('stop_event');
        expect(single.data.settings).not.toHaveProperty('fade_in_ms');
        expect(single.data.settings).not.toHaveProperty('fade_out_ms');
    });

    it('authors a specific support collider and a default footstep clip', () => {
        const draft = componentDraft('audio_source', effects.id, 'guard', effects);
        Object.assign(draft.audioSource, {playback: 'on_event', eventKind: 'footstep', footstepActor: 'guard',
            footstepSurface: 'bridge', stepCm: '64', pitchVariationCents: '45'});
        const build = () => componentFromDraft(draft, {
            kind: 'box', half_extents: [1, 1, 1], offset: [0, 0, 0],
        }, [], []);
        const saved = build();
        if (saved.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        expect(validAudioSourceSettings(saved.data.settings)).toBe(true);
        expect(saved.data.settings.event).toEqual({kind: 'footstep', actor: 'guard', surface: 'bridge', step_cm: 64});
        expect(componentDraft('audio_source', effects.id, 'guard', saved).audioSource)
            .toMatchObject({footstepActor: 'guard', footstepSurface: 'bridge', stepCm: '64', pitchVariationCents: '45'});
        draft.audioSource.footstepSurface = '';
        const fallback = build();
        if (fallback.data.kind !== 'audio_source') throw new Error('Expected an audio source');
        expect(fallback.data.settings.event).toEqual({kind: 'footstep', actor: 'guard', step_cm: 64});
        expect(validAudioSourceSettings({...fallback.data.settings, loop: true})).toBe(false);
        draft.audioSource.stepCm = '501';
        expect(build).toThrow('Footstep spacing');
        draft.audioSource.stepCm = '60';
        draft.audioSource.footstepActor = '';
        expect(build).toThrow('character key');
    });

    it('selects the requested source, shows its spatial setup, and sends the exact saved marker to Animation', async () => {
        const {session, openMarker, audition} = setup();
        expect(await session.open('audio-workspace', sceneSubject, music.id)).toBe(true);
        const fixture = TestBed.createComponent(AudioWorkspace);
        fixture.detectChanges();
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).toContain('audio/steps.wav');
        expect(fixture.nativeElement.textContent).toContain('Far distance');
        const buttons = Array.from(fixture.nativeElement.querySelectorAll('button') as NodeListOf<HTMLButtonElement>);
        buttons.find(button => button.textContent?.includes('Open Saved Animation Marker'))?.click();
        expect(openMarker).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
            library: 'authored', asset: {id: 'movement'}, markerId: 'step-left', componentId: music.id,
        }), expect.any(Function));
        buttons.find(button => button.textContent?.includes('Preview Audio'))?.click();
        expect(audition.play).toHaveBeenCalledExactlyOnceWith(expect.any(Symbol), expect.objectContaining({
            owner: {kind: 'scene', scene_id: 'courtyard', key: 'guard'},
        }), music.id, .5, expect.any(Function));
        audition.stop.mockClear();
        fixture.destroy();
        expect(audition.stop).toHaveBeenCalledOnce();
    });

    it('keeps the original pane on a cancelled review or a changed selection', async () => {
        const {session, reviews, selectView, selected} = setup();
        reviews.setReviewers([() => false]);
        expect(await session.open('audio-workspace', sceneSubject, effects.id)).toBe(false);
        reviews.setReviewers([() => {
            selected.set({key: 'other', name: 'Other', component_views: [effects]});
            return true;
        }]);
        expect(await session.open('audio-workspace', sceneSubject, effects.id)).toBe(false);
        expect(selectView).not.toHaveBeenCalled();
    });

    it('writes only the selected source Prop component and disables audition in Play', async () => {
        const {session, editComponent, execute, playing} = setup();
        expect(await session.open('audio-workspace', propSubject, effects.id)).toBe(true);
        expect(session.audioScope()?.owner).toEqual({kind: 'prop', key: 'guard', preview_token: 'preview-guard'});
        const intent = {kind: 'replace', component: {...effects, enabled: false}, expected: JSON.stringify(effects)} as const;
        expect(await session.apply({...intent, component: music})).toBe(false);
        expect(await session.apply(intent)).toBe(true);
        expect(editComponent).toHaveBeenCalledExactlyOnceWith('guard', intent);
        expect(execute).not.toHaveBeenCalled();
        playing.set(true);
        expect(session.audioScope()).toBeNull();
        expect(await session.apply(intent)).toBe(false);
    });
});
