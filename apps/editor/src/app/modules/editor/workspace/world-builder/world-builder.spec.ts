import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import {defaultDraft} from '../game-builder/game-builder.models';
import {WorldBuilder} from './world-builder';
import {WorldSession} from './world-session';
import {WorldActions} from './world-actions';
import {type WorldRecipe, type WorldReview, entry, fromSketch, point, shape} from './world-builder.models';

function forest(): WorldRecipe {
    const layer = {id: 'trees', name: 'Trees', enabled: true, bucket: 'trees'};
    const tree = shape('area', layer, [point(1, 2), point(4, 5), point(8, 1)]);
    return {
        schema_version: 1, id: 'forest', name: 'Forest Clearing', seed: 23, bounds: [-32,-16,32,16], terrain: true,
        tile_size: 32, grid: 2, erosion: 1, layers: [layer], drawings: [tree], pins: [],
        buckets: [{id: 'trees', name: 'Woodland', kind: 'trees', entries: [entry('starter:oak', 'trees')]}],
    };
}

describe('World Builder recipes', () => {
    it('transforms sketch origin, rotation and scale, leaves entrances clear and keeps gameplay in Game Builder', () => {
        const sketch = {...defaultDraft(), grid: ['sw', 'oe'], scale: 2, cell_size: 2, rotation_degrees: 90};
        sketch.origin = [3, 0, -5];
        const world = fromSketch(forest(), sketch);
        const spawn = world.drawings.find(item => item.id.startsWith('spawn-'))!;
        expect(spawn.points[0].x).toBeCloseTo(1);
        expect(spawn.points[0].z).toBeCloseTo(-3);
        expect(spawn.width).toBe(4);
        expect(world.layers.find(layer => layer.id === spawn.layer)?.bucket).toBe('');
        expect(world.drawings.map(d => d.kind)).toEqual(['area', 'erase', 'line', 'point', 'erase']);
        expect(world.drawings[0].points.length).toBe(4);
        expect(sketch.grid).toEqual(['sw', 'oe']);
        expect(() => fromSketch(forest(), defaultDraft())).toThrow('Paint');
    });
});

describe('World Builder workspace', () => {
    let fixture: ComponentFixture<WorldBuilder>;
    let root: HTMLElement;
    let state: WorldSession;
    let actions: WorldActions;
    let source: WorldRecipe;
    let review: WorldReview;
    const generation = signal(1);
    const revision = signal(1);
    const assets = signal(1);
    const appliedRevision = signal<string | null>(null);
    let applied: WorldRecipe | null;
    const request = vi.fn(async (action: string, data: unknown): Promise<unknown> => {
        switch (action) {
            case 'status': return {forest: source, current: applied, scene: 'main', allow_proposals: false, pending: null};
            case 'library': return {buckets: [], worlds: []};
            case 'preview': return {job_id: 'job'};
            case 'poll': return review;
            case 'save_world': return {...data as object, hash: 'newhash', changed_buckets: [], missing: []};
            default: return {};
        }
    });
    const button = (name: string) => [...root.querySelectorAll<HTMLButtonElement>('button')]
        .find(node => node.textContent?.trim() === name)!;
    const click = async (name: string) => {
        button(name).click();
        await fixture.whenStable();
    };
    beforeEach(async () => {
        request.mockClear();
        generation.set(1);
        revision.set(1);
        assets.set(1);
        appliedRevision.set(null);
        applied = null;
        source = forest();
        review = {state: 'ready', has_view: true, preview_hash: 'digest', warnings: [], blocked: [], skipped: 0,
            added: 1, moved: 0, removed: 0, preserved: 2, tiles: 2, batches: 1,
            placements: [{id: 'item', segment: '', bucket: 'trees', drawing: source.drawings[0].id, position: [3,0,3],
                yaw: 0, scale: 1, entry: source.buckets[0].entries[0].id}]};
        await TestBed.configureTestingModule({
            imports: [WorldBuilder],
            providers: [{provide: EditorService, useValue: {
                workspaceGeneration: generation, assetCatalogVersion: assets,
                snapshot: () => ({active_scene_id: 'main', revision: revision(), project: {}, scenes: [],
                    document: {organization: {world_revision: appliedRevision()}}}),
                assets: async () => [], modelAssets: () => [], catalogueFiles: () => [], capabilities: () => null,
                worldBuilder: request, gameBuilder: async () => [],
            }}],
        }).compileComponents();
        fixture = TestBed.createComponent(WorldBuilder);
        state = fixture.debugElement.injector.get(WorldSession);
        actions = fixture.debugElement.injector.get(WorldActions);
        root = fixture.nativeElement;
        await vi.waitFor(() => expect(root.textContent).toContain('Generate World'));
    });

    it('edits a segment, rolls a single area and preserves its identity through draft Undo and Redo', async () => {
        const drawing = source.drawings[0];
        state.selectDrawing(drawing, drawing.points[0].id);
        state.patchPoint(drawing.points[0].id, {asset: 'oak'});
        state.reroll();
        expect(state.drawing()?.points[0]).toEqual({...drawing.points[0], asset: 'oak', reroll: 1});
        expect(state.drawing()?.reroll).toBe(0);
        await fixture.whenStable();
        await click('Undo');
        expect(state.recipe().drawings[0].points[0].reroll).toBe(0);
        await click('Redo');
        expect(state.recipe().drawings[0].points[0].reroll).toBe(1);
        expect(drawing.points[0].asset).toBe('');
    });

    it('accepts keyboard drawing and Escape cancels without changing the draft', async () => {
        await click('Line');
        const surface = root.querySelector('.surface')!;
        const key = async (value: string) => {
            surface.dispatchEvent(new KeyboardEvent('keydown', {key: value, bubbles: true}));
            await fixture.whenStable();
        };
        for (const value of [' ', 'ArrowRight', ' ', 'Escape']) await key(value);
        expect(state.recipe()).toBe(source);
        for (const value of [' ', 'ArrowRight', ' ', 'Enter']) await key(value);
        expect(state.drawing()?.kind).toBe('line');
        expect(state.drawing()?.points.map(p => p.x)).toEqual([1, 2]);
        expect(source.drawings.length).toBe(1);
    });

    it('rejects changed input and allows only a fresh reviewed batch', async () => {
        await click('Generate World');
        expect(request).toHaveBeenCalledWith('preview', {recipe: source});
        expect(request).not.toHaveBeenCalledWith('apply', expect.anything());
        await click('3D Preview');
        expect(request).toHaveBeenCalledWith('view', {job_id: 'job'});
        revision.set(2);
        await fixture.whenStable();
        expect(request).toHaveBeenCalledWith('close_view', {});
        expect(button('Apply Changes').disabled).toBe(true);
        await click('Preview');
        assets.set(2);
        await fixture.whenStable();
        expect(button('Apply Changes').disabled).toBe(true);
        await click('Preview');
        await click('Apply Changes');
        expect(request).toHaveBeenCalledWith('apply', {job_id:'job', preview_hash:'digest'});
        expect(actions.review()).toBeNull();
    });

    it('tracks grouped scene undo and redo without overwriting a separate dirty sketch', async () => {
        state.change({seed: 44});
        await click('Generate World');
        await click('Apply Changes');
        expect(state.history().dirty()).toBe(false);
        applied = {...source, seed: 3};
        appliedRevision.set('prior');
        await vi.waitFor(() => expect(state.recipe().seed).toBe(3));
        applied = {...source, seed: 44};
        appliedRevision.set('new');
        await vi.waitFor(() => expect(state.recipe().seed).toBe(44));
        state.change({seed: 25});
        applied = null;
        appliedRevision.set(null);
        await vi.waitFor(() => expect(state.notice()).toContain('unsaved drawing'));
        expect(state.recipe().seed).toBe(25);
    });

    it('compares bucket changes before adoption and updates blueprint tags against the saved hash', async () => {
        const bucket = source.buckets[0];
        request.mockResolvedValueOnce({bucket: {...bucket, entries: [{...bucket.entries[0],weight: 4}]},hash:'shared',missing:[]});
        await click('Library');
        await actions.loadBucket(bucket.id);
        await fixture.whenStable();
        expect(root.textContent).toContain('weight 1 → 4');
        expect(state.bucket().entries[0].weight).toBe(1);
        await click('Adopt changes');
        expect(state.bucket().entries[0].weight).toBe(4);
        await click('Library');
        await click('Save blueprint');
        const tags = root.querySelector<HTMLInputElement>('input[placeholder="forest, path"]')!;
        tags.value = 'forest,  pine , ';
        tags.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        await click('Update blueprint');
        expect(request).toHaveBeenCalledWith('save_world', expect.objectContaining({expected_hash:'newhash',tags:['forest','pine']}));
    });

    it('keeps a pinned placement fixed until explicitly restored and blocks conflicts', async () => {
        await click('Preview');
        state.selectPlacement(review.placements[0]);
        await fixture.whenStable();
        await click('Pin');
        expect(state.pin()).toMatchObject({fixed: true, position: [3,0,3], id:'item'});
        expect(button('Reroll selection').disabled).toBe(true);
        await click('Restore generated');
        await click('Reroll selection');
        expect(state.pin()).toMatchObject({fixed:false, reroll:1});
        review = {...review, blocked:['Overlapping gate']};
        await click('Preview');
        expect(root.textContent).toContain('Overlapping gate');
        expect(button('Apply Changes').disabled).toBe(true);
    });

    it('does not publish an abandoned preview or a revoked proposal', async () => {
        let finish!: (report: WorldReview) => void;
        request.mockResolvedValueOnce({job_id:'slow'}).mockImplementationOnce(() => new Promise(resolve => finish = resolve));
        const pending = actions.preview();
        await vi.waitFor(() => expect(request).toHaveBeenCalledWith('poll', {job_id:'slow'}));
        actions.cancel();
        finish(review);
        await pending;
        expect(actions.review()).toBeNull();
        expect(request).toHaveBeenCalledWith('cancel', {job_id:'slow'});
        const proposal = {id:'agent', summary:'Grow trees', world: forest()};
        state.status.update(status => status && {...status, pending: proposal});
        actions.loadProposal(proposal);
        await actions.preview();
        state.status.update(status => status && {...status, pending: null});
        await actions.apply();
        expect(request).not.toHaveBeenCalledWith('apply', expect.anything());
        actions.leaveProposal();
        expect(state.recipe()).toBe(source);
    });

    it('keeps weights when reconnecting sources and binds export to the saved revision', async () => {
        await click('Buckets');
        await click('Replace source');
        await click('Pine · Starter');
        expect(state.bucket().entries[0]).toMatchObject({asset:'starter:pine', weight:1, id: source.buckets[0].entries[0].id});
        await click('Library');
        await click('Save blueprint');
        await click('Export');
        expect(request).toHaveBeenCalledWith('export_world', {id:'forest',expected_hash:'newhash'});
        state.change({name:'Changed'});
        await fixture.whenStable();
        expect(button('Export').disabled).toBe(true);
        generation.set(2);
        await fixture.whenStable();
        expect(state.history().dirty()).toBe(false);
    });

    it('exposes accessible controls for the world and its inspectors', async () => {
        for (const page of ['World','Inspector','Library','Buckets','Review']) {
            if (page === 'Inspector') state.selectDrawing(source.drawings[0], source.drawings[0].points[0].id);
            await click(page);
            const result = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
            expect(result.violations.map(issue => [page,issue.id,issue.nodes.map(n => n.target)])).toEqual([]);
        }
    }, 15000);
})
