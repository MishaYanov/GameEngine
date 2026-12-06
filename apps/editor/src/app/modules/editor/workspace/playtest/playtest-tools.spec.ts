import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {type PlaytestComparison, type PlaytestRouteSummary, type PlaytestStatus, readPlaytestSummary} from '../../../../core/editor/playtest.models';
import {WorkspaceDraftReview} from '../workspace-draft-review';
import {PlaytestTools} from './playtest-tools';

const route: PlaytestRouteSummary = {
    identity: {entry_scene_id: 'west', entry_scene_path: 'scenes/west.json', fixed_hz: 60, playable_fingerprint: 'ab'.repeat(32)},
    end: 'complete', elapsed_ticks: 120, sampled_ticks: 24, idle_ticks: 12, position_samples: 3,
    scenes: [{scene_id: 'west', scene_generation: 0, entry_tick: 0}, {scene_id: 'east', scene_generation: 1, entry_tick: 60}],
    checkpoints: [{name: 'bridge', scene_id: 'west', scene_generation: 0, tick: 30},
        {name: 'tower', scene_id: 'east', scene_generation: 1, tick: 100}],
};
const revised: PlaytestRouteSummary = {...route, identity: {...route.identity, playable_fingerprint: 'cd'.repeat(32)},
    elapsed_ticks: 60, sampled_ticks: 24, idle_ticks: 24, end: 'limit_reached',
    checkpoints: [{name: 'tower', scene_id: 'east', scene_generation: 1, tick: 60}]};
const compared: PlaytestComparison = {baseline: route, revised, same_identity: false, same_checkpoint_order: false,
    elapsed_seconds_delta: -1, idle_seconds_delta: 0.2};

async function setup() {
    const generation = signal(3);
    const snapshot = signal({mode: 'edit', active_scene_id: 'west', revision: 12});
    const playing = signal(false);
    const dirty = signal(false);
    const state = signal<PlaytestStatus>({recording: 'idle', replaying: false});
    const arm = vi.fn(async (_scope: WorkspaceAssetScope) => {
        state.set({recording: 'armed', replaying: false});
    });
    const exportTrace = vi.fn<(_scope: WorkspaceAssetScope) => Promise<PlaytestRouteSummary | null>>()
        .mockImplementation(async () => {
            state.set({recording: 'idle', replaying: false, result: route});
            return route;
        });
    const replay = vi.fn<(_scope: WorkspaceAssetScope) => Promise<boolean>>().mockImplementation(async () => {
        state.set({recording: 'idle', replaying: true});
        playing.set(true);
        snapshot.set({mode: 'play', active_scene_id: 'west', revision: 14});
        return true;
    });
    const cancel = vi.fn(async (_scope: WorkspaceAssetScope) => {
        state.set({recording: 'idle', replaying: false});
    });
    const compare = vi.fn<(_scope: WorkspaceAssetScope) => Promise<PlaytestComparison | null>>().mockResolvedValue(compared);
    const draftReview = vi.fn(async (_target: unknown, execute: () => Promise<void>) => { await execute(); return true; });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {nativeAvailable: true, capabilities: () => ({playtest_traces: true}),
            workspaceGeneration: generation, snapshot, playing, dirty, busy: () => false,
            armPlaytest: arm, exportPlaytest: exportTrace, openPlaytestReplay: replay, comparePlaytests: compare, cancelPlaytest: cancel,
            playtestStatus: async () => state(),
            authoringScope: async (workspaceGeneration: number) => ({workspaceGeneration, nativeGeneration: 17, revision: snapshot().revision}),
        }},
        {provide: WorkspaceDraftReview, useValue: {capture: () => ({generation: generation(), sceneId: snapshot().active_scene_id}), run: draftReview}},
    ]});
    const fixture = TestBed.createComponent(PlaytestTools);
    const root: HTMLElement = fixture.nativeElement;
    await fixture.whenStable();
    root.querySelector<HTMLElement>('summary')!.click();
    const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
    return {fixture, root, generation, snapshot, playing, dirty, state, arm, exportTrace, compare, replay, cancel, draftReview, button};
}

it('arms a saved scene, observes normal Play, and exports the live route without stopping Play', async () => {
    const tools = await setup();
    tools.dirty.set(true);
    await tools.fixture.whenStable();
    expect(tools.button('Record Next Play').disabled).toBe(true);
    expect(tools.root.textContent).toContain('Save All');
    tools.dirty.set(false);
    await vi.waitFor(() => expect(tools.button('Record Next Play').disabled).toBe(false));
    tools.button('Record Next Play').click();
    await vi.waitFor(() => expect(tools.root.textContent).toContain('Press Play to begin.'));
    expect(tools.arm).toHaveBeenCalledExactlyOnceWith({workspaceGeneration: 3, nativeGeneration: 17, revision: 12});

    tools.playing.set(true);
    tools.state.set({recording: 'recording', replaying: false});
    tools.snapshot.set({mode: 'play', active_scene_id: 'west', revision: 13});
    await vi.waitFor(() => expect(tools.button('Export Playtest').disabled).toBe(false));
    tools.button('Export Playtest').click();
    await vi.waitFor(() => expect(tools.root.textContent).toContain('Playtest exported.'));
    expect(tools.playing()).toBe(true);
    expect(tools.root.textContent).toContain('2.00 s · 120 ticks');
    expect(tools.root.textContent).toContain('bridge · west · tick 30');
    expect(tools.root.textContent).toContain('tower · east · tick 100');
});

it('uses draft review and native validation before replay, and exposes scoped cancellation', async () => {
    const tools = await setup();
    await vi.waitFor(() => expect(tools.button('Replay Playtest').disabled).toBe(false));
    tools.replay.mockRejectedValueOnce(new Error('The playable fingerprint changed.'));
    tools.button('Replay Playtest').click();
    await vi.waitFor(() => expect(tools.root.querySelector('[role="alert"]')?.textContent).toContain('fingerprint changed'));
    expect(tools.playing()).toBe(false);
    expect(tools.draftReview).toHaveBeenCalledOnce();
    tools.button('Replay Playtest').click();
    await vi.waitFor(() => expect(tools.button('Cancel Replay')).toBeDefined());
    expect(tools.replay).toHaveBeenLastCalledWith({workspaceGeneration: 3, nativeGeneration: 17, revision: 12});
    tools.button('Cancel Replay').click();
    await vi.waitFor(() => expect(tools.root.textContent).toContain('Playtest canceled.'));
    expect(tools.cancel).toHaveBeenCalledExactlyOnceWith({workspaceGeneration: 3, nativeGeneration: 17, revision: 14});
});

it('keeps a completed comparison through dialog cancellation and drops a stale result after project change', async () => {
    const tools = await setup();
    tools.button('Compare Playtests').click();
    await vi.waitFor(() => expect(tools.root.querySelector('.comparison')).toBeTruthy());
    const report = tools.root.querySelector('.comparison')!;
    expect(report.textContent).toContain('Playable identities differ');
    expect(report.textContent).toContain('Elapsed change -1.00 s · Idle change +0.20 s');
    expect(report.textContent).toContain(route.identity.playable_fingerprint);
    expect(report.textContent).toContain(revised.identity.playable_fingerprint);
    tools.compare.mockResolvedValueOnce(null);
    tools.button('Compare Playtests').click();
    await vi.waitFor(() => expect(tools.compare).toHaveBeenCalledTimes(2));
    expect(tools.root.querySelector('.comparison')).toBe(report);
    let incoming!: (value: PlaytestComparison) => void;
    tools.compare.mockReturnValueOnce(new Promise(resolve => { incoming = resolve; }));
    await vi.waitFor(() => expect(tools.button('Compare Playtests').disabled).toBe(false));
    tools.button('Compare Playtests').click();
    await vi.waitFor(() => expect(tools.compare).toHaveBeenCalledTimes(3));
    tools.generation.set(4);
    incoming(compared);
    await tools.fixture.whenStable();
    expect(tools.root.querySelector('.comparison')).toBeNull();
});

it('rejects over-budget routes, malformed fingerprints, absolute paths and checkpoints in the wrong scene', () => {
    expect(readPlaytestSummary(route)).toEqual(route);
    for (const invalid of [{...route, elapsed_ticks: 100_001}, {...route, idle_ticks: 25},
        {...route, identity: {...route.identity, entry_scene_path: 'C:/secret/scenes/main.json'}},
        {...route, identity: {...route.identity, playable_fingerprint: 'xyz'}},
        {...route, checkpoints: [{...route.checkpoints[0], scene_id: 'east'}]},
        {...route, checkpoints: Array.from({length: 4097}, () => route.checkpoints[0])},
    ]) expect(() => readPlaytestSummary(invalid)).toThrow('invalid playtest route');
});
