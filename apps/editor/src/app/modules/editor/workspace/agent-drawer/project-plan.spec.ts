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
    it('reviews a focused setup then saves a verified task against the displayed hash', async () => {
        const {fixture, root, gameBuilder} = setup();
        const reviewed = vi.fn();
        fixture.componentInstance.requested.subscribe(reviewed);
        let revision = 'first';
        const source = () => ({
            id: 'v', hash: revision, issues: [],
            tasks: [
                {id:'intro', title:'Meet the keeper', line:4, action:revision === 'first' ? 'accept' : 'done',
                    section:'Characters', acceptance:'Check the dialogue.', priority:'high', after:[], links:[], missing:[], waiting_for:[]},
                {id:'torch', title:'Add daylight', line:5, action: 'setup', section:'Setting',
                    acceptance:'See the path.', priority:'normal', after:[], links:['setup:lighting'], missing:['setup:lighting'], waiting_for:[]},
                {id:'camp', title:'Return to camp', line:6, action:'blocked', section:'Setting', after:['torch'],
                    acceptance:'Find shelter.', priority:'low', links:[], missing:[], waiting_for:['torch']},
            ],
            progress: {done:revision === 'first' ? 0 : 1, total:3, ready:1, setup:1, checks:0, blocked:1},
        });
        gameBuilder.mockImplementation(async (action, input) => {
            const args = input as Record<string, unknown>;
            if (action === 'design' && args['action'] === 'complete_task') {
                revision = 'second';
                return {id:'v', hash: revision, shared:false};
            }
            if (action === 'design') return {documents:[{title:'Story',id:'v',hash:revision,shared:revision === 'first'}]};
            return {world:null,setup:args['task_id'] ? {steps:['lighting']} : null,steps:[],objects:1,source:args['id'] ? source() : null};
        });
        fixture.componentInstance.open();
        await fixture.whenStable();
        const select = root.querySelectorAll('select')[2];
        select.value = 'v';
        select.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const button = (text: string) => Array.from(root.querySelectorAll('button')).find(b => b.textContent.includes(text))!;
        expect(root.textContent).toContain('Needs Add daylight');
        expect(root.textContent).toContain('saves a private revision');
        expect(root.textContent).toContain('Check the dialogue');
        button('Review linked setup').click();
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('project_plan', expect.objectContaining({id:'v',task_id:'torch',expected_hash:'first'}));
        expect(reviewed).toHaveBeenCalledWith({world:null,setup:{steps:['lighting']}});
        button('Mark complete').click();
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('design',{action:'complete_task',id:'v',task_id:'intro',expected_hash:'first'});
        expect(root.textContent).toContain('1 of 3 complete');
        expect(root.textContent).not.toContain('Mark complete');
    });

    it('refreshes task evidence when gameplay finishes and displays a suggested fix without applying it', async () => {
        const {fixture, root, gameBuilder, runner} = setup();
        fixture.componentInstance.open();
        await fixture.whenStable();
        gameBuilder.mockClear();
        runner.result.set({state:'failed',evidence:{ticks:30,fixed_hz:60,checks:[
            {id:'ground',name:'Ground',detail:'The player fell.',passed:false,fix:'Inspect the trail for a gap.'},
        ]}});
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('project_plan',{starter:'map'});
        expect(root.textContent).toContain('Inspect the trail for a gap.');
        expect(gameBuilder).not.toHaveBeenCalledWith('apply',expect.anything());
    });

    it('sends Crossroads as a distinct starter and opens the reviewed world', async () => {
        const {fixture, root, gameBuilder} = setup();
        const accepted = vi.fn();
        fixture.componentInstance.requested.subscribe(accepted);
        fixture.componentInstance.open();
        await fixture.whenStable();
        const select = root.querySelectorAll('select')[1];
        expect(select.querySelector('option[value="village"]')?.textContent).toBe('Village');
        expect(select.querySelector('option[value="crossroads"]')?.textContent).toBe('Crossroads');
        gameBuilder.mockImplementation(async action => action === 'design' ? {documents: []}
            : {world: 'crossroads', steps: [], objects: 0, revision: 4});
        select.value = 'crossroads';
        select.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(gameBuilder).toHaveBeenCalledWith('project_plan', expect.objectContaining({starter: 'crossroads'}));
        Array.from(root.querySelectorAll('button')).find(b => b.textContent.includes('Open crossroads'))!.click();
        await fixture.whenStable();
        expect(accepted).toHaveBeenCalledWith(expect.objectContaining({world: 'crossroads'}));
    });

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
