import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import axe from 'axe-core';
import {EditorService} from '../../../../core/editor/editor.service';
import {GameplayWizard} from './gameplay-wizard';

describe('Project Gameplay', () => {
    const base = {project: {name: 'Workshop'}, mode: 'edit', revision: 2, dirty: false, scenes: []};
    const scope = {workspaceGeneration: 1, nativeGeneration: 3, revision: 2};
    const dialog = HTMLDialogElement.prototype;
    const modal = Object.getOwnPropertyDescriptor(dialog, 'showModal');
    const close = Object.getOwnPropertyDescriptor(dialog, 'close');

    beforeAll(() => {
        Object.defineProperty(dialog, 'showModal', {configurable: true, value(this: HTMLDialogElement) {
            this.open = true;
        }});
        Object.defineProperty(dialog, 'close', {configurable: true, value(this: HTMLDialogElement) {
            this.open = false;
            this.dispatchEvent(new Event('close'));
        }});
    });

    afterAll(() => {
        if (modal) Object.defineProperty(dialog, 'showModal', modal);
        else Reflect.deleteProperty(dialog, 'showModal');
        if (close) Object.defineProperty(dialog, 'close', close);
        else Reflect.deleteProperty(dialog, 'close');
    });

    async function setup(patch = {}) {
        const service = {
            snapshot: signal({...base, ...patch}), workspaceGeneration: signal(1),
            authoringScope: vi.fn().mockResolvedValue(scope), createGameplayModule: vi.fn().mockResolvedValue({}),
        };
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: service}]});
        const fixture = TestBed.createComponent(GameplayWizard);
        fixture.componentInstance.show();
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        return {fixture, root, service, create: root.querySelector<HTMLButtonElement>('button[dialog-actions]')};
    }

    it('offers accessible choices and submits the displayed project revision', async () => {
        const {root, create, service, fixture} = await setup();
        expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
        root.querySelector<HTMLInputElement>('input[value=gameplay_counter]')!.click();
        create!.click();
        await fixture.whenStable();
        expect(service.createGameplayModule).toHaveBeenCalledWith('gameplay_counter', scope);
    });

    it('rejects an obsolete revision before writing anything', async () => {
        const {root, create, service, fixture} = await setup();
        service.authoringScope.mockResolvedValue({...scope, revision: 3});
        create!.click();
        await fixture.whenStable();
        expect(service.createGameplayModule).not.toHaveBeenCalled();
        expect(root.textContent).toContain('project changed');
    });

    it('requires Save All', async () => {
        const {root, create} = await setup({dirty: true});
        expect(create).toBeNull();
        expect(root.textContent).toContain('Save All');
    });
});
