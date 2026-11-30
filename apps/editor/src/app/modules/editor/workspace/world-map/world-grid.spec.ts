import {ComponentFixture, TestBed} from '@angular/core/testing';
import {signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {WorldGridDraft, WorldGridReview} from '../../../../core/editor/world-authoring.models';
import {WorldGrid} from './world-grid';

describe('WorldGrid', () => {
    let fixture: ComponentFixture<WorldGrid>;
    let root: HTMLElement;
    const revision = signal(1);
    const generation = signal(7);
    const preview = vi.fn(async (draft: WorldGridDraft): Promise<WorldGridReview> => ({
        request: {...draft, expected_revision: revision(), expected_generation: generation()},
        workspaceGeneration: generation(),
        preview: {
            cells: [{
                scene_id: 'region-a01', asset_path: 'scenes/regions/a01.json',
                bounds: {min: [-1500, -10, -1500], max: [-1000, 100, -1000]}
            }],
            scene_limit: 64, remaining_scenes: 62, worst_resident_cells: 4
        },
    }));
    const create = vi.fn(async () => {
    });
    const action = (name: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
        .find(button => button.textContent?.trim() === name)!;

    beforeEach(async () => {
        revision.set(1);
        generation.set(7);
        preview.mockClear();
        create.mockClear();
        await TestBed.configureTestingModule({
            imports: [WorldGrid], providers: [{
                provide: EditorService, useValue: {
                    workspaceGeneration: generation, snapshot: () => ({revision: revision()}),
                    previewWorldGrid: preview, createWorldGrid: create,
                },
            }]
        }).compileComponents();
        fixture = TestBed.createComponent(WorldGrid);
        root = fixture.nativeElement;
        fixture.componentRef.setInput('worldId', 'greatwood');
        await fixture.whenStable();
    });

    it('applies only a confirmed grid preview at the same revision', async () => {
        expect(action('Create Cells').disabled).toBe(true);
        action('Preview Grid').click();
        await fixture.whenStable();
        expect(preview).toHaveBeenCalledWith(expect.objectContaining({world: 'greatwood', rows: 6, columns: 6}));
        expect(root.textContent).toContain('Estimated peak residency 4 cells');
        expect(action('Create Cells').disabled).toBe(false);
        revision.set(2);
        await fixture.whenStable();
        expect(action('Create Cells').disabled).toBe(true);
        action('Preview Grid').click();
        await fixture.whenStable();
        action('Create Cells').click();
        await fixture.whenStable();
        expect(create).toHaveBeenCalledOnce();
        expect(create).toHaveBeenCalledWith(expect.objectContaining({request: expect.objectContaining({expected_revision: 2})}));
    });
});
