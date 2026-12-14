import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../../core/editor/editor.service';
import {type DesignDocument, type DesignTask, replaceSection, scaffold, sections, taskBrief, updateTask} from './design-markdown';
import {DesignDraft, DesignWorkspace} from './design-workspace';

const story = {kind: 'story' as const, label: 'Story', headings: ['Setting', 'Characters']};
const document: DesignDocument = {
    id: 'story', kind: 'story', hash: 'hash-1', shared: true, title: 'Old Road',
    markdown: '# Old Road\n\n## Setting\nAt dusk\n\n## Characters\nThe player must follow clues.',
};

describe('Design Markdown', () => {
    it('keeps custom Markdown and fenced sections intact when changing one guided field', () => {
        const source = '# Title\n\n## Setting\nOld\n\n## Characters\n~~~\n## Not a section\n~~~\n';
        expect(sections(source).map(section => section.name)).toEqual(['Setting', 'Characters']);
        expect(replaceSection(source, sections(source)[0], 'New')).toBe(source.replace('Old', 'New'));
        expect(sections(scaffold(story, [document]).markdown)[0].text).toBe('');
        expect(scaffold(story, [document]).id).toBe('story-2');
    });

    it('converts a suggestion to a checkbox and preserves the source links on verification', () => {
        const task: DesignTask = {
            line: 2, id: 'one', section: 'Setting', title: '', checked: false, suggested: true,
            after: [], links: [], setup_steps: ['player'], acceptance: '', priority: 'normal', status: 'suggested',
        };
        const draft = updateTask('# Journey\nPlayers must jump [[setup:player]]', task);
        expect(draft).toBe('# Journey\n- [ ] Players must jump [[setup:player]]');
        expect(updateTask(draft, {...task, suggested: false})).toContain('- [x] Players must jump [[setup:player]]');
        expect(taskBrief(document, task, false)).toContain('story / Setting / line 2');
        expect(taskBrief(document, task, false)).toContain('hash-1');
        expect(taskBrief(document, task, true)).toContain('unsaved local draft');
    });
});

describe('Design workspace', () => {
    let fixture: ComponentFixture<DesignWorkspace>;
    let root: HTMLElement;
    const generation = signal(3);
    const revision = signal(7);
    let tasks: DesignTask[] = [];
    const bridge = vi.fn(async (operation: string, payload: {action: string; markdown?: string}) => {
        if (operation === 'import_markdown') return '# Notes\n<img src="data:," alt="unsafe">';
        if (operation === 'export_markdown') return true;
        if (payload.action === 'list') return {documents: [document], templates: [story]};
        if (payload.action === 'read') return document;
        if (payload.action === 'save') return {...document, markdown: payload.markdown, shared: false, hash: 'hash-2'};
        if (payload.action === 'validate') return {revision: revision(), issues: [], tasks};
        if (payload.action === 'share') return {shared: false};
        throw new Error('Unexpected operation');
    });
    const button = (label: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
        .find(item => item.textContent?.trim() === label)!;
    const click = async (label: string) => {
        button(label).click();
        await fixture.whenStable();
    };

    beforeEach(async () => {
        tasks = [];
        generation.set(3);
        revision.set(7);
        bridge.mockClear();
        await TestBed.configureTestingModule({
            imports: [DesignWorkspace], providers: [{provide: EditorService, useValue: {
                workspaceGeneration: generation,
                snapshot: () => ({revision: revision(), scenes: [], selection: [], document: {entities: []}}),
                modelAssets: () => [], catalogueFiles: () => [], assetCatalogVersion: () => 0, gameBuilder: bridge,
            }}],
        }).compileComponents();
        fixture = TestBed.createComponent(DesignWorkspace);
        root = fixture.nativeElement;
        await fixture.whenStable();
        const format = root.querySelector<HTMLSelectElement>('[aria-label="New document type"]')!;
        format.value = 'story';
        format.dispatchEvent(new Event('change'));
        await fixture.whenStable();
    });

    it('keeps a private draft until save and guards project navigation', async () => {
        await click('New');
        expect(fixture.componentInstance.canLeaveProject()).toBe(false);
        const textarea = root.querySelector('textarea')!;
        textarea.value = 'A quiet crossing';
        textarea.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Save');
        expect(bridge).toHaveBeenCalledWith('design', expect.objectContaining({
            action: 'save', id: 'story-2', kind: 'story', expected_hash: null, markdown: expect.stringContaining('A quiet crossing'),
        }));
        expect(fixture.componentInstance.canLeaveProject()).toBe(true);
        expect(button('Share with AI')).toBeDefined();
    });

    it('treats imported markup as plain text and resets drafts when the project changes', async () => {
        await click('Import .md');
        await click('Preview');
        expect(root.querySelector('img')).toBeNull();
        expect(root.textContent).toContain('<img');
        generation.set(4);
        await fixture.whenStable();
        expect(root.textContent).not.toContain('<img');
        expect(fixture.componentInstance.dirty()).toBe(false);
    });

    it('invalidates the task report on authoring changes', async () => {
        await click('New');
        await click('Validate & tasks');
        expect(root.textContent).toContain('0 issues');
        revision.set(8);
        await fixture.whenStable();
        expect(root.textContent).toContain('Validate again');
    });

    it('opens a suggested setup step without changing a document or scene', async () => {
        tasks = [{
            id: 'one', title: 'Player must spawn indoors', checked: false, suggested: true, line: 3, section: 'Setting',
            setup_steps: ['spawn'], after: [], links: [], acceptance: '', priority: 'normal', status: 'suggested',
        }];
        const configured = vi.fn();
        fixture.componentInstance.setupRequested.subscribe(configured);
        await click('New');
        await click('Validate & tasks');
        await click('Set up Spawning');
        expect(configured).toHaveBeenCalledWith('spawn');
        expect(bridge).not.toHaveBeenCalledWith('design', expect.objectContaining({action: 'save'}));
        expect(bridge).not.toHaveBeenCalledWith('apply', expect.anything());
    });

    it('keeps edits made during task completion and shows the new revision as private', async () => {
        const library = root.querySelector<HTMLSelectElement>('[aria-label="Saved document"]')!;
        library.value = document.id;
        library.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const field = root.querySelector('textarea')!;
        field.value = 'An unsaved draft';
        field.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        const updated = {...document, shared: false, hash: 'hash-2', markdown: document.markdown.replace('At dusk', 'At dawn')};
        TestBed.inject(DesignDraft).taskCompleted(updated, document.hash);
        await fixture.whenStable();
        expect(root.querySelector('textarea')!.value).toBe('An unsaved draft');
        expect(button('Save').disabled).toBe(true);
        expect(button('Share with AI').disabled).toBe(true);
        expect(library.textContent).not.toContain('shared');
        await click('Discard…');
        await click('Discard');
        expect(root.querySelector('textarea')!.value).toContain('At dawn');
        expect(button('Share with AI').disabled).toBe(false);
        expect(fixture.componentInstance.canLeaveProject()).toBe(true);
    });

    it('can revoke a grant while keeping unsaved local edits', async () => {
        const library = root.querySelector<HTMLSelectElement>('[aria-label="Saved document"]')!;
        library.value = document.id;
        library.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const textarea = root.querySelector('textarea')!;
        textarea.value = 'An unsaved draft';
        textarea.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Revoke AI access');
        expect(bridge).toHaveBeenCalledWith('design', expect.objectContaining({
            action: 'share', id: 'story', shared: false, expected_hash: document.hash,
        }));
        expect(root.querySelector('textarea')!.value).toBe('An unsaved draft');
        expect(fixture.componentInstance.dirty()).toBe(true);
    });

    it('requires explicit approval of the reviewed revision for proposed edits', async () => {
        fixture.componentRef.setInput('proposal', {id: document.id, markdown: '# New story', expected_hash: document.hash});
        await fixture.whenStable();
        await click('Compare revisions');
        expect(bridge).not.toHaveBeenCalledWith('design', expect.objectContaining({action: 'save'}));
        await click('Approve and save');
        expect(bridge).toHaveBeenCalledWith('design', expect.objectContaining({
            action: 'save', proposal: true, expected_hash: document.hash, markdown: '# New story',
        }));
    });
});
