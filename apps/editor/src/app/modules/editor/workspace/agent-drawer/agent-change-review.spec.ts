import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {AgentAnswerActions} from './agent-answer-actions';
import {AgentChangeReview} from './agent-change-review';
import {interpretSceneEdit, readSuggestedSceneEdit} from './agent-task.models';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}));

const gates = [
    {key: 'gate-a', name: 'Gate', path: 'First Ward / Gate', position: [0, 0, 0], component_kinds: [], editable: true},
    {key: 'gate-b', name: 'Gate', path: 'Second Ward / Gate', position: [1, 2, 3], component_kinds: ['collider'], editable: true},
];

describe('Agent scene change review', () => {
    const snapshot = signal({mode: 'edit', transaction: null, revision: 7, active_scene_id: 'room'});
    const refresh = vi.fn(async () => undefined);
    const invokeMock = vi.mocked(invoke);
    let previousRequest: {request_id: string} | null;

    beforeEach(() => {
        vi.clearAllMocks();
        previousRequest = null;
        snapshot.set({mode: 'edit', transaction: null, revision: 7, active_scene_id: 'room'});
        invokeMock.mockImplementation(async (method, args) => {
            if (method === 'editor_agent_find_targets') return {scene_id: 'room', targets: gates, truncated: false};
            if (method === 'editor_agent_preview_proposal') {
                previousRequest = (args as {request: {request_id: string}}).request;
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
                {provide: EditorService, useValue: {snapshot, workspaceGeneration: () => 3, refresh}},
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
