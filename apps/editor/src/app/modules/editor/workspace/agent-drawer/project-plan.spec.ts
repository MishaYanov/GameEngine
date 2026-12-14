import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import {GameplayRunner} from '../playtest/gameplay-checks';
import {ProjectPlan} from './project-plan';

function setup() {
    const snapshot = signal({active_scene_id:'main',revision:4,mode:'edit'});
    const workspaceGeneration = signal(1);
    const builderApplied = signal(0);
    const gameBuilder = vi.fn(async (action:string, _data:unknown): Promise<unknown> => {
        if (action === 'design') return {documents:[{title:'Village',id:'v',hash:'one',shared:false}]};
        if (action === 'project_plan') return {world:'village',objects:0,steps:[{id:'map',complete:false}],revision:snapshot().revision};
        return {state:'passed'};
    });
    TestBed.configureTestingModule({imports:[ProjectPlan],providers:[{provide:EditorService,useValue:{
        snapshot, workspaceGeneration, builderApplied, gameBuilder
    }}]});
    const fixture = TestBed.createComponent(ProjectPlan);
    fixture.detectChanges();
    const root:HTMLElement=fixture.nativeElement;
    return {fixture, root, gameBuilder, snapshot, workspaceGeneration, builderApplied, runner:TestBed.inject(GameplayRunner)};
}

describe('Project plan and gameplay evidence', () => {
    it('reviews the same document before handing off and invalidates the plan after a scene edit', async () => {
        const {fixture,root,gameBuilder,snapshot} = setup();
        const accepted=vi.fn();
        fixture.componentInstance.requested.subscribe(accepted);
        fixture.componentInstance.open();
        await fixture.whenStable();
        const select = root.querySelectorAll('select')[2];
        select.value = 'v';
        select.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('project_plan',expect.objectContaining({id:'v',expected_hash:'one'}));
        const open=Array.from(root.querySelectorAll('button')).find(b=>b.textContent.includes('Open village'))!;
        open.click();
        await fixture.whenStable();
        expect(accepted).toHaveBeenCalledWith(expect.objectContaining({world:'village'}));
        snapshot.update(s=>({...s,revision:5}));
        fixture.detectChanges();
        expect(root.textContent).not.toContain('Open village');
    });

    it('does not open a builder when the plan was collapsed during revalidation', async () => {
        const {fixture, root, gameBuilder} = setup();
        const accepted = vi.fn();
        fixture.componentInstance.requested.subscribe(accepted);
        fixture.componentInstance.open();
        await fixture.whenStable();
        let finish!: (value: unknown) => void;
        gameBuilder.mockImplementationOnce(() => new Promise(resolve => { finish = resolve; }));
        Array.from(root.querySelectorAll('button')).find(b => b.textContent.includes('Open village'))!.click();
        root.querySelector<HTMLButtonElement>('.toggle')!.click();
        finish({documents: []});
        await fixture.whenStable();
        expect(accepted).not.toHaveBeenCalled();
        expect(root.querySelector('.steps')).toBeNull();
        fixture.componentInstance.open();
        await fixture.whenStable();
        expect(root.textContent).toContain('Open village');
    });

    it('hands off the manual animation step when there is no setup draft', async () => {
        const {fixture, root, gameBuilder} = setup();
        gameBuilder.mockImplementation(async action => action === 'design' ? {documents: []} : {
            world: null, setup: null, next: 'inspector', steps: [{id: 'animation', complete: false}],
            revision: 4, objects: 1, assets: {},
        });
        const accepted = vi.fn();
        fixture.componentInstance.requested.subscribe(accepted);
        fixture.componentInstance.open();
        await fixture.whenStable();
        Array.from(root.querySelectorAll('button')).find(b => b.textContent.includes('Configure animation'))!.click();
        await fixture.whenStable();
        expect(accepted).toHaveBeenCalledWith({world: null, setup: null, manual: 'animation'});
    });

    it('checks only opted-in edits and resets permissions on a new project',async()=>{
        const {fixture,gameBuilder,builderApplied,runner,workspaceGeneration}=setup();
        builderApplied.set(1);
        await fixture.whenStable();
        expect(gameBuilder).not.toHaveBeenCalled();
        runner.auto.set(true);
        builderApplied.set(2);
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('run_checks',{});
        expect(runner.result()?.state).toBe('passed');
        workspaceGeneration.set(2);
        await fixture.whenStable();
        expect(runner.result()).toBeNull();
        expect(runner.auto()).toBe(false);
    });

    it('discards a late result from another scene',async()=>{
        const {runner,snapshot,gameBuilder}=setup();
        let finish!: (value: unknown) => void;
        gameBuilder.mockImplementationOnce(() => new Promise(resolve => {finish=resolve;}));
        const pending=runner.run();
        expect(runner.busy()).toBe(true);
        snapshot.update(s=>({...s,active_scene_id:'other'}));
        expect(runner.busy()).toBe(false);
        finish({state:'passed'});
        await pending;
        expect(runner.result()).toBeNull();
        expect(runner.busy()).toBe(false);
    });
});
