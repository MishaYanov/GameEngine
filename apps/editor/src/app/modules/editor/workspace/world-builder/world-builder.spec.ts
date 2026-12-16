import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import {defaultDraft} from '../game-builder/game-builder.models';
import {WorldBuilder} from './world-builder';
import {WorldSession} from './world-session';
import {WorldActions} from './world-actions';
import {curvePath} from './drawing-canvas';
import {buildLot} from './settlement';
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
    it('turns four drawn corners into a measured floor with a door along the first side', () => {
        const world = forest();
        const lot = shape('area', world.layers[0], [point(0,0),point(8,0),point(8,5),point(0,5)]);
        world.drawings = [lot];
        const change = buildLot(world, lot, 'cottage');
        expect(change.drawings?.[0]).toMatchObject({id: lot.id, kind:'point', points:[{x:4,z:2.5}]});
        expect(change.buckets?.at(-1)?.entries[0]).toMatchObject({asset:'starter:cottage',length:8,depth:5,yaw:[180,180]});
        expect(world.drawings[0].points.length).toBe(4);
        const village = buildLot(world, lot, 'village');
        expect(village.drawings?.[0].kind).toBe('area');
        expect(village.buckets?.at(-1)?.entries).toHaveLength(2);
        expect(() => buildLot(world, {...lot,points:lot.points.slice(0,3)}, 'workshop')).toThrow(/four corners/);
    });
    it('builds a configurable two-storey settlement and reserves room for stairs', () => {
        const world = forest();
        const site = shape('area', world.layers[0], [point(0,0),point(6,0),point(6,8),point(0,8)]);
        world.drawings = [site];
        const change = buildLot(world,site,'village',{floors:2,spacing:12,workshops:100,density:.06});
        expect(change.drawings?.[0]).toMatchObject({density:.06,spacing:12});
        expect(change.buckets?.at(-1)?.entries).toMatchObject([{asset:'starter:workshop',floors:2,depth:8}]);
        const home = buildLot(world,site,'cottage',{floors:2});
        expect(home.buckets?.at(-1)?.entries[0]).toMatchObject({floors:2,depth:8});
        const small = {...site,points:site.points.map(p => ({...p,z:p.z/2}))};
        expect(() => buildLot(world,small,'workshop',{floors:2})).toThrow(/stairwell/);
    });
    it('curves drawn paths but retains explicitly assigned straight segments', () => {
        const nodes = [point(0,0),point(10,4),point(20,0)];
        const {bounds} = forest();
        expect(curvePath(nodes,bounds).split('L')).toHaveLength(13);
        nodes[1].asset = 'stone';
        expect(curvePath(nodes,bounds)).toBe('M0 0L10 4L20 0');
    });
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
            case 'status': return {forest: source, crossroads: {...source, name: 'Crossroads'}, village: {...source, name: 'Crossroads Village'}, current: applied,
                scene: 'main', allow_proposals: false, pending: null};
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
        // The toolbar renders from status before the starter libraries and assets have finished loading.
        await vi.waitFor(() => expect(button('Generate World')?.disabled).toBe(false));
    });

    it('returns to Game Builder before terrain is applied without discarding or applying a drawing draft', async () => {
        const requestSetup = vi.fn();
        fixture.componentInstance.gameRequested.subscribe(requestSetup);
        state.change({seed: 421});
        await fixture.whenStable();
        expect(button('Back to Game Builder').disabled).toBe(false);
        await click('Back to Game Builder');
        expect(requestSetup).toHaveBeenCalledWith(null);
        expect(state.recipe().seed).toBe(421);
        expect(state.history().dirty()).toBe(true);
        expect(request).not.toHaveBeenCalledWith('apply', expect.anything());
    });

    it('opens Crossroads and edits a curved river with a single undo', async () => {
        fixture.componentRef.setInput('starter','crossroads');
        await vi.waitFor(() => expect(state.recipe().name).toBe('Crossroads'));
        const line = shape('line', source.layers[0], [point(0,0),point(8,2),point(15,0)]);
        state.change({drawings:[line], buckets:[{...source.buckets[0],kind:'paths'}]});
        state.selectDrawing(line);
        state.page.set('Inspector');
        await fixture.whenStable();
        const select = root.querySelector<HTMLOptionElement>('option[value="river"]')!.closest('select')!;
        expect(select.querySelector<HTMLOptionElement>('option[value="street"]')!.disabled).toBe(false);
        select.value = 'river';
        select.dispatchEvent(new Event('change'));
        expect(state.drawing()).toMatchObject({road:'river',width:4,height:.8});
        state.historyStep(false);
        expect(state.recipe().drawings[0].road).toBeFalsy();
    });

    it('opens the requested village starter without replacing a dirty draft or changing the scene', async () => {
        fixture.componentRef.setInput('starter','village');
        await vi.waitFor(() => expect(state.recipe().name).toBe('Crossroads Village'));
        state.change({seed: 275});
        fixture.componentRef.setInput('starter','forest');
        await vi.waitFor(() => expect(state.notice()).toContain('unsaved draft'));
        expect(state.recipe().seed).toBe(275);
        expect(request).not.toHaveBeenCalledWith('apply',expect.anything());
    });

    it('selects and undoes a bridge, then adjusts the active ground layer in one edit', async () => {
        const layer = source.layers[0];
        const line = {...shape('line',layer,[point(0,0),point(9,0)]), width:1};
        state.change({drawings:[line], buckets:[{...source.buckets[0],kind:'paths'}]});
        state.selectDrawing(line);
        state.page.set('Inspector');
        await fixture.whenStable();
        const select = root.querySelector<HTMLOptionElement>('option[value="bridge"]')!.closest('select')!;
        select.value = 'bridge';
        select.dispatchEvent(new Event('change'));
        expect(state.drawing()).toMatchObject({road:'bridge',width:2});
        expect(actions.live()).toBe(true);
        state.historyStep(false);
        expect(state.recipe().drawings[0]).toEqual(line);
        state.change({drawings:source.drawings, buckets:[{...source.buckets[0],kind:'ground'}]});
        await fixture.whenStable();
        const blend = button('Blend layer edges');
        blend.parentElement!.querySelector('input')!.value = '4';
        blend.click();
        expect(state.recipe().drawings[0].falloff).toBe(4);
        expect(request).not.toHaveBeenCalledWith('apply',expect.anything());
    });

    it('rerolls one layer as a reversible edit, preserving other layers and fixed pins', () => {
        const layer = {...source.layers[0], id: 'second'};
        const other = {...source.drawings[0], layer: layer.id, id: 'other'};
        const pins = [{id: 'other:point', drawing: 'other', entry: '', position: null, fixed: true, detached:false, reroll:0}];
        state.change({layers: [...source.layers,layer],drawings: [...source.drawings,other], pins});
        state.rerollLayer();
        expect(state.recipe().drawings[0].reroll).toBe(1);
        expect(state.recipe().drawings[1]).toBe(other);
        expect(state.recipe().pins).toBe(pins);
        state.historyStep(false);
        expect(state.recipe().drawings[0].reroll).toBe(0);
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

    it('refreshes only the latest live draft and keeps editing available while a preview is running', async () => {
        let finish!: (report: WorldReview) => void;
        state.page.set('Inspector');
        request.mockResolvedValueOnce({job_id: 'old'}).mockImplementationOnce(() => new Promise(resolve => finish = resolve));
        actions.live.set(true);
        state.change({seed: 45});
        state.change({seed: 46});
        await vi.waitFor(() => expect(request).toHaveBeenCalledWith('poll', {job_id: 'old'}), {timeout:3000});
        expect(actions.busy()).toBe(false);
        expect(actions.refreshing()).toBe(true);
        state.change({seed: 47});
        await vi.waitFor(() => expect(request).toHaveBeenCalledWith('cancel', {job_id: 'old'}));
        finish({...review,preview_hash:'superseded'});
        await vi.waitFor(() => expect(actions.review()?.preview_hash).toBe('digest'), {timeout:3000});
        expect(request.mock.calls.filter(([method]) => method === 'preview')).toHaveLength(2);
        expect(actions.stale()).toBe(false);
        expect(state.page()).toBe('Inspector');
        expect(request).not.toHaveBeenCalledWith('apply',expect.anything());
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

    it('isolates pending bucket changes and saved hashes when the workspace changes', async () => {
        const bucket = source.buckets[0];
        actions.adoption.set({bucket, hash: 'previous-project', missing: []});
        actions.adoptBucket();
        actions.adoption.set({bucket, hash: 'pending-update', missing: []});
        actions.live.set(true);
        generation.set(2);
        expect(actions.adoption()).toBeNull();
        expect(actions.live()).toBe(false);
        await fixture.whenStable();
        await vi.waitFor(() => expect(state.status()).toBeTruthy());
        await actions.saveBucket();
        expect(request).toHaveBeenCalledWith('save_bucket', {bucket});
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
