import {CUSTOM_ELEMENTS_SCHEMA, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {AgentAnswerActions} from './agent-answer-actions';
import {EditorAgentConversation} from './agent-conversation';
import {AgentDrawer} from './agent-drawer';
import {AgentDrawerService} from './agent-drawer.service';
import {McpAccessSession} from './mcp-access-session';
import {AgentSelectionContextService, type AgentSelectionContext} from './agent-selection-context';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}));
vi.mock('@tauri-apps/api/event', () => ({listen: vi.fn()}));

describe('Agent drawer', () => {
    function createDrawer() {
        const context = signal<AgentSelectionContext | null>(null);
        const pinned = signal(false);
        const pinnedLabel = signal<string | null>(null);
        const scope = {workspaceGeneration: 5, nativeGeneration: 12, revision: 2};
        const selected: AgentSelectionContext = {subject: {
            address: {kind: 'scene', scene: 'main', object: 'lamp'}, contentRevision: 1, access: 'scene-edit', scope,
        }, label: 'Lamp', breadcrumb: 'Hall / Lamp'};

        TestBed.configureTestingModule({imports: [AgentDrawer], providers: [AgentDrawerService, McpAccessSession,
            {provide: EditorService, useValue: {nativeAvailable: true, workspaceGeneration: () => 5,
                snapshot: () => ({mode: 'edit', active_scene_id: 'main', revision: 2})}},
            {provide: ViewportEditorService, useValue: {state: () => ({workspace_generation: 12})}},
            {provide: AgentAnswerActions, useValue: {notice: () => null, pending: () => false}},
            {provide: AgentSelectionContextService, useValue: {context, pinned, pinnedLabel, componentIds: () => ['lamp-light']}},
        ]});
        TestBed.overrideComponent(EditorAgentConversation, {set: {imports: [], schemas: [CUSTOM_ELEMENTS_SCHEMA]}});
        const fixture = TestBed.createComponent(AgentDrawer);
        fixture.detectChanges();
        const view: HTMLElement = fixture.nativeElement;
        const subject = view.querySelector('[aria-label="Agent context"]')!;
        return {fixture, view, subject, context, pinned, pinnedLabel, selected};
    }

    it('shows the primary Ask flow with engine help, selection, or an unavailable pin', () => {
        const {fixture, view, subject, context, pinned, pinnedLabel, selected} = createDrawer();
        expect(subject.textContent).toContain('Engine help');
        expect(view.querySelector<HTMLDetailsElement>('.ask-options')?.open).toBe(false);
        expect(view.querySelector('form button[type="submit"]')?.textContent).toContain('Ask Agent');
        expect(view.querySelector('form > .controls')?.textContent).toContain('Draft Edit');

        context.set(selected);
        fixture.detectChanges();
        expect(subject.textContent).toContain('Editor selection');
        expect(subject.textContent).toContain('Hall / Lamp');
        expect(view.querySelector('.ask-options select#agent-component')).not.toBeNull();

        pinned.set(true);
        pinnedLabel.set(selected.label);
        context.set(null);
        fixture.detectChanges();
        expect(subject.textContent).toContain('Pinned selection unavailable');
        expect(subject.textContent).toContain('Unpin');
        expect(subject.textContent).not.toContain('Engine help');
    });

    it('shows an offline excerpt by default, keeps source details compact, and explains an empty search', async () => {
        let send: (payload: Record<string, unknown>) => void = () => {};
        vi.mocked(invoke).mockResolvedValue(undefined);
        vi.mocked(listen).mockImplementation(async (_name, callback) => {
            send = payload => callback({event: 'editor-agent-session', id: 1, payload});
            return () => {};
        });
        const {fixture, view, selected} = createDrawer();
        const session = fixture.debugElement.injector.get(AgentDrawerService);
        await session.start('How do I add a light?', selected);
        const id = session.answers()[0].id;
        const finish = (answerId: string) => send({type: 'finished', workspace_generation: 12, id: answerId, status: 'retrieval_only'});
        const citation = {corpus: 'engine-help', source_id: 'objects', relative_path: 'authoring-objects.md',
            heading: 'Add a point or directional light', ordinal: 1, source_revision: 'version', content_hash: 'hash'};
        send({type: 'sources', workspace_generation: 12, id, citations: [
            {citation, excerpt: 'Choose Objects, then Point Light.'},
            {citation: {...citation, heading: 'Edit light settings', ordinal: 2}, excerpt: 'Set intensity and range in the Inspector.'},
        ], observed: {name: 'Lamp', entity_key: 'lamp', selected_component: 'lamp-light',
            transform: {position: [0, 1, 0], rotation: [0, Math.PI / 2, 0], scale: [1, 1, 1]},
            components: [{id: 'lamp-light', type_id: 'point_light', schema_version: 1, enabled: false}],
        }});
        finish(id);
        fixture.detectChanges();

        const answer = view.querySelector('[aria-label="Agent answers"] article')!;
        expect(answer.querySelector('.top-reference blockquote')?.textContent).toContain('Choose Objects, then Point Light.');
        expect(answer.querySelector<HTMLDetailsElement>('.answer-sources')?.open).toBe(false);
        expect(answer.querySelector('.answer-sources summary')?.textContent).toContain('Sources · 2');
        expect(Array.from(answer.querySelectorAll('.answer-sources .source-id'), label => label.textContent)).toEqual(['[S1]', '[S2]']);
        expect(answer.querySelector('.source-path')?.textContent).toContain('authoring-objects.md');
        expect(answer.querySelector('.observed summary')?.textContent).toContain('Object details · Lamp');
        expect(answer.querySelector('.observed dl')?.textContent).toContain('0, 90, 0');
        expect(answer.querySelector('.observed li')?.textContent).toContain('disabled');
        expect(view.querySelector('.brief')?.previousElementSibling?.getAttribute('aria-label')).toBe('Agent answers');

        await session.start('Unmatched question', null);
        finish(session.answers()[1].id);
        fixture.detectChanges();
        const empty = view.querySelector('[aria-label="Agent answers"] article:last-child')!;
        expect(empty.querySelector('[role="status"]')?.textContent).toContain('No matching references');
        expect(empty.querySelector('.answer-sources')).toBeNull();
    });
});
