import {ComponentFixture, TestBed} from '@angular/core/testing';
import {signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ProjectObjectSearch} from '../../../../core/editor/world-authoring.models';
import {WorldObjectSearch} from './world-object-search';

describe('WorldObjectSearch', () => {
    let fixture: ComponentFixture<WorldObjectSearch>;
    let root: HTMLElement;
    const generation = signal(7);
    const query = vi.fn();
    const searchInput = () => root.querySelector('input')!;
    const form = () => root.querySelector('form')!;

    beforeEach(async () => {
        generation.set(7);
        query.mockReset();
        await TestBed.configureTestingModule({
            imports: [WorldObjectSearch], providers: [{
                provide: EditorService, useValue: {workspaceGeneration: generation, searchProjectObjects: query},
            }]
        }).compileComponents();
        fixture = TestBed.createComponent(WorldObjectSearch);
        fixture.componentRef.setInput('available', true);
        root = fixture.nativeElement;
        await fixture.whenStable();
    });

    function type(value: string): void {
        searchInput().value = value;
        searchInput().dispatchEvent(new Event('input', {bubbles: true}));
    }

    it('shows matching scene identity and passes the exact chosen object and Agent intent', async () => {
        const result = {
            workspace_generation: 7, revision: 2,
            hits: ['cell-a01', 'cell-f03'].map(scene_id => ({
                scene_id, object_key: `oak-${scene_id}`, display_name: 'Oak', hierarchy_path: 'Forest / Oak',
            })),
        };
        query.mockResolvedValue(result satisfies ProjectObjectSearch);
        const reveal = vi.fn();
        fixture.componentInstance.revealRequested.subscribe(reveal);
        type('Oak');
        form().dispatchEvent(new SubmitEvent('submit', {cancelable: true}));
        await fixture.whenStable();
        expect(root.querySelectorAll('.result')).toHaveLength(2);
        expect(root.textContent).toContain('cell-a01');
        expect(root.textContent).toContain('cell-f03');
        root.querySelector<HTMLButtonElement>('[aria-label="Ask Agent about Oak in cell-f03"]')!.click();
        expect(reveal).toHaveBeenCalledExactlyOnceWith({hit: result.hits[1], ask: true});
    });

    it('drops late search results after the query or workspace changes', async () => {
        let resolve!: (hits: ProjectObjectSearch) => void;
        query.mockImplementation(() => new Promise(result => {
            resolve = result;
        }));
        type('Old tree');
        form().dispatchEvent(new SubmitEvent('submit', {cancelable: true}));
        type('New tree');
        generation.set(8);
        resolve({
            workspace_generation: 7, revision: 1, hits: [{
                scene_id: 'old-scene', object_key: 'old-tree', display_name: 'Old tree', hierarchy_path: 'Forest',
            }]
        });
        await fixture.whenStable();
        expect(root.querySelector('.result')).toBeNull();
        expect(root.textContent).not.toContain('Searching all scenes');
    });
});
