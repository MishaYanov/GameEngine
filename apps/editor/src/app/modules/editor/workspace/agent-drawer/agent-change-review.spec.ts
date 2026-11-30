import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import type {FoliageReview} from '../../../../core/editor/world-authoring.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {AgentAnswerActions} from './agent-answer-actions';
import {AgentChangeReview} from './agent-change-review';
import {interpretFoliageClearance, interpretSceneEdit, readSuggestedSceneEdit} from './agent-task.models';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}));

const gates = [
    {key: 'gate-a', name: 'Gate', path: 'First Ward / Gate', position: [0, 0, 0], component_kinds: [], editable: true},
    {key: 'gate-b', name: 'Gate', path: 'Second Ward / Gate', position: [1, 2, 3], component_kinds: ['collider'], editable: true},
];

const worldRegions = [
    {world: 'room', scene: 'west'},
    {world: 'room', scene: 'east'},
];

const stroke: FoliageReview = {
    workspaceGeneration: 3,
    request: {
        expected_generation: 12, expected_revision: 7, scene_id: 'room', center_xz: [10, 20], radius_metres: 8,
        operation: {
            kind: 'paint', seed: 9, count: 1, minimum_spacing_metres: 2, scale_range: [1, 1],
            yaw_range_degrees: [0, 0], palette: [{asset_id: 'catalog-oak', weight: 1}], trunk_collider: false
        },
    },
    preview: {
        scene_id: 'room', removals: [], rejected: 0, preview_hash: 'a'.repeat(64),
        placements: [{position: [10, 0, 20], asset_id: 'catalog-oak'}],
    },
};

describe('Agent scene change review', () => {
    const initialSnapshot = {
        mode: 'edit', transaction: null, revision: 7, active_scene_id: 'room',
        project: {world_regions: worldRegions}
    };
    const snapshot = signal(initialSnapshot);
    const refresh = vi.fn(async () => undefined);
    const invokeMock = vi.mocked(invoke);
    let previousRequest: { request_id: string; operation: { kind: string } } | null;

    beforeEach(() => {
        vi.clearAllMocks();
        previousRequest = null;
        snapshot.set(initialSnapshot);
        invokeMock.mockImplementation(async (method, args) => {
            if (method === 'editor_agent_find_targets') return {scene_id: 'room', targets: gates, truncated: false};
            if (method === 'editor_agent_preview_proposal') {
                previousRequest = (args as { request: NonNullable<typeof previousRequest> }).request;
                if (previousRequest.operation.kind === 'place_foliage') return {
                    scene_id: 'room', revision: 7, workspace_generation: 12, request_id: previousRequest.request_id,
                    changes: [], foliage_placement: {placements: stroke.preview.placements, rejected: 0},
                };
                if (previousRequest.operation.kind === 'thin_foliage') return {
                    scene_id: 'room', revision: 7, workspace_generation: 12, request_id: previousRequest.request_id,
                    changes: [], world_clear: {
                        trail_key: 'crossing', protected: 1, cells: [
                            {
                                scene_id: 'west',
                                removals: [{object_key: 'birch', display_name: 'Birch', position: [0, 0, 0]}]
                            },
                        ]
                    },
                };
                return {scene_id: 'room', revision: 7, workspace_generation: 12, request_id: previousRequest.request_id,
                    changes: [{...gates[1], before: {name: 'Gate', position: [1, 2, 3]},
                        after: {name: 'North Gate', position: [1, 2, 3]}}]};
            }
            if (method === 'editor_agent_apply_proposal') return {...previousRequest, changed: 1, revision: 8};
            return false;
        });
        TestBed.configureTestingModule({
            imports: [AgentChangeReview],
            providers: [
                {
                    provide: EditorService, useValue: {
                        snapshot, workspaceGeneration: () => 3, refresh,
                        assets: async () => [],
                        listWorldTrails: async () => [{name: 'Crossing', object_key: 'crossing'}],
                        modelAssets: () => [{name: 'Oak', path: 'models/oak.glb', asset_id: 'catalog-oak'}],
                    }
                },
                {provide: ViewportEditorService, useValue: {state: () => ({workspace_generation: 12})}},
                {provide: AgentAnswerActions, useValue: {}},
            ],
        });
    });

    async function prepare() {
        const fixture = TestBed.createComponent(AgentChangeReview);
        fixture.detectChanges();
        const element = fixture.nativeElement as HTMLElement;
        const getButton = (label: string) => [...element.querySelectorAll('button')].find(x => x.textContent?.trim() === label)!;
        await fixture.componentInstance.prepareRequest('Rename Gate to "North Gate"');
        fixture.detectChanges();
        expect(element.textContent).toContain('First Ward / Gate');
        expect(element.textContent).toContain('Second Ward / Gate');
        expect(getButton('Preview Changes').disabled).toBe(true);
        (element.querySelectorAll('input[type=checkbox]')[1] as HTMLInputElement).click();
        fixture.detectChanges();
        getButton('Preview Changes').click();
        await fixture.whenStable();
        expect(element.textContent).toContain('North Gate');
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_preview_proposal', {request: {
            workspace_generation: 12, revision: 7, request_id: expect.any(String),
            targets: ['gate-b'], operation: {kind: 'rename', name: 'North Gate'},
        }});
        return {fixture, element, getButton};
    }

    it('asks for a duplicate-name choice, reviews the exact target, and sends only the immutable preview ID to Apply', async () => {
        const {fixture, getButton} = await prepare();
        getButton('Apply Changes').click();
        await fixture.whenStable();
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_apply_proposal', {
            request: {workspace_generation: 12, request_id: previousRequest?.request_id},
        });
        expect(refresh).toHaveBeenCalledOnce();
    });

    it('blocks an outdated preview and discards its native handle', async () => {
        const {fixture, element, getButton} = await prepare();
        snapshot.update(current => ({...current, revision: 8}));
        fixture.detectChanges();
        expect(element.textContent).toContain('The scene changed');
        expect(getButton('Apply Changes').disabled).toBe(true);
        getButton('Discard Preview').click();
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_discard_proposal', {
            request: {workspace_generation: 12, request_id: previousRequest?.request_id},
        });
        expect(invokeMock.mock.calls.some(([command]) => command === 'editor_agent_apply_proposal')).toBe(false);
    });

    it('creates a preview from a marked point with no unrelated selection targets', async () => {
        const fixture = TestBed.createComponent(AgentChangeReview);
        fixture.componentRef.setInput('markedPoints', [[4, 1, 8]]);
        fixture.detectChanges();
        await fixture.componentInstance.prepareRequest('Place a point light here');
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_preview_proposal', {request: {
            workspace_generation: 12, revision: 7, request_id: expect.any(String), targets: [],
            operation: {kind: 'create_point_light', name: 'Point Light', position: [4, 1, 8]},
        }});
    });

    it('transfers exact reviewed placements to the Agent and requires separate approval', async () => {
        const fixture = TestBed.createComponent(AgentChangeReview);
        fixture.detectChanges();
        await fixture.componentInstance.prepareFoliageReview(stroke);
        fixture.detectChanges();
        const root = fixture.nativeElement as HTMLElement;
        const {expected_generation: _generation, expected_revision: _revision, ...draft} = stroke.request;
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_preview_proposal', {
            request: {
                workspace_generation: 12, revision: 7, request_id: expect.any(String), targets: [],
                operation: {kind: 'place_foliage', draft, preview_hash: stroke.preview.preview_hash},
            }
        });
        expect(root.textContent).toContain('1 to place in room');
        expect(root.textContent).toContain('10, 0, 20');
        expect(invokeMock.mock.calls.some(([name]) => name === 'editor_agent_apply_proposal')).toBe(false);
        [...root.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Apply Changes')!.click();
        await fixture.whenStable();
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_apply_proposal', {
            request: {workspace_generation: 12, request_id: previousRequest?.request_id},
        });
    });

    it('asks for exact trail, cells, and keep assets before a foliage preview', async () => {
        const fixture = TestBed.createComponent(AgentChangeReview);
        fixture.detectChanges();
        const prompt = 'Thin the trees within 10 metres of this trail. Keep the oaks.';
        expect(interpretFoliageClearance(prompt)).toEqual({distance: 10, keep: 'oaks'});
        await fixture.componentInstance.prepareRequest(prompt);
        fixture.detectChanges();
        const root = fixture.nativeElement as HTMLElement;
        const pick = root.querySelector<HTMLSelectElement>('#agent-clear-trail')!;
        const preview = [...root.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Preview Changes')!;
        expect(preview.disabled).toBe(true);
        pick.value = 'crossing';
        pick.dispatchEvent(new Event('change', {bubbles: true}));
        root.querySelector<HTMLInputElement>('fieldset input[type="checkbox"]')!.click();
        fixture.detectChanges();
        expect(preview.disabled).toBe(true);
        [...root.querySelectorAll<HTMLInputElement>('fieldset input[type="checkbox"]')].at(-1)!.click();
        fixture.detectChanges();
        expect(preview.disabled).toBe(false);
        preview.click();
        await fixture.whenStable();
        expect(root.textContent).toContain('west · 1 to remove');
        expect(invokeMock).toHaveBeenCalledWith('editor_agent_preview_proposal', {
            request: {
                workspace_generation: 12, revision: 7, request_id: expect.any(String), targets: [],
                operation: {
                    kind: 'thin_foliage', world: 'room', trail_key: 'crossing', cell_ids: ['west'],
                    within_metres: 10, keep_asset_ids: ['catalog-oak']
                },
            }
        });
    });

    it('accepts only one fenced supported draft from model output', () => {
        const hint = '```scene-edit\nMove this by 0, 1, 0\n```';
        expect(readSuggestedSceneEdit('Move the light up.\n' + hint)).toBe('Move this by 0, 1, 0');
        expect(readSuggestedSceneEdit(hint + '\n' + hint)).toBeNull();
        expect(readSuggestedSceneEdit('```scene-edit\nDelete all\n```')).toBeNull();
        expect(readSuggestedSceneEdit('Move this by 0, 1, 0')).toBeNull();
    });

    it('only drafts the explicit supported command shapes', () => {
        expect(interpretSceneEdit('Move this by [0, 1.5, -2]')).toEqual({
            target: '', operation: {kind: 'move_by', delta: [0, 1.5, -2]},
        });
        expect(interpretSceneEdit('Rename "West Gate" to East Gate')).toEqual({
            target: 'West Gate', operation: {kind: 'rename', name: 'East Gate'},
        });
        expect(interpretSceneEdit('Move West Gate to 1, 2, Infinity')).toBeNull();
        expect(interpretSceneEdit('Delete all the objects')).toBeNull();
        expect(interpretSceneEdit('Place a point light here', [[4, 1, 8]])).toEqual({
            target: '', operation: {kind: 'create_point_light', name: 'Point Light', position: [4, 1, 8]},
        });
    });
});
