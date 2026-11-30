import {ComponentFixture, TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';

import {EditorFileMenu} from './editor-file-menu';

describe('EditorFileMenu', () => {
    const capabilities = signal({demo_project: false});
    let component: EditorFileMenu;
    let fixture: ComponentFixture<EditorFileMenu>;

    beforeEach(async () => {
        capabilities.set({demo_project: false});
        await TestBed.configureTestingModule({
            imports: [EditorFileMenu],
            providers: [{provide: EditorService, useValue: {nativeAvailable: true, capabilities}}],
        }).compileComponents();

        fixture = TestBed.createComponent(EditorFileMenu);
        component = fixture.componentInstance;
        await fixture.whenStable();
    });

    it('should create', () => {
        expect(component).toBeTruthy();
    });

    it('keeps New Project disabled when project navigation is blocked', async () => {
        const root = fixture.nativeElement as HTMLElement;
        const button = root.querySelector<HTMLButtonElement>('.file-menu button')!;
        const menu = root.querySelector<HTMLElement>('.file-menu')!;
        const hidePopover = vi.fn();
        Object.defineProperty(menu, 'hidePopover', {value: hidePopover});

        expect(button.textContent).toContain('New Project');
        expect(button.disabled).toBe(true);
        button.click();
        await fixture.whenStable();
        expect(hidePopover).not.toHaveBeenCalled();
    });

    it('requests blank and demo setup through the workspace review', async () => {
        capabilities.set({demo_project: true});
        fixture.componentRef.setInput('canOpen', true);
        await fixture.whenStable();
        const root = fixture.nativeElement as HTMLElement;
        const menu = root.querySelector<HTMLElement>('.file-menu')!;
        const hidePopover = vi.fn();
        Object.defineProperty(menu, 'hidePopover', {value: hidePopover});
        const setupRequests: string[] = [];
        component.projectSetupRequested.subscribe(template => setupRequests.push(template));

        const [blank, sample] = menu.querySelectorAll<HTMLButtonElement>('button');
        expect(blank.textContent).toContain('New Project');
        expect(sample.textContent).toContain('Open Demo Project');
        blank.click();
        sample.click();

        expect(hidePopover).toHaveBeenCalledTimes(2);
        expect(setupRequests).toEqual(['blank', 'cinder_oath']);
    });

    it('disables all project actions if the editor becomes busy or starts Play', async () => {
        fixture.componentRef.setInput('canOpen', true);
        await fixture.whenStable();
        fixture.componentRef.setInput('canOpen', false);
        await fixture.whenStable();
        const buttons = [...(fixture.nativeElement as HTMLElement).querySelectorAll<HTMLButtonElement>('.file-menu button')];
        expect(buttons.map(button => button.disabled)).toEqual([true, true, false, true]);
        expect(buttons.some(button => button.textContent?.includes('Demo Project'))).toBe(false);
    });

    it('closes the File popover before requesting Settings or Exit', async () => {
        fixture.componentRef.setInput('canExit', true);
        await fixture.whenStable();
        const menu = (fixture.nativeElement as HTMLElement).querySelector<HTMLElement>('.file-menu')!;
        const hidePopover = vi.fn();
        Object.defineProperty(menu, 'hidePopover', {value: hidePopover});
        const requests: string[] = [];
        component.settingsRequested.subscribe(() => requests.push('settings'));
        component.exitRequested.subscribe(() => requests.push('exit'));
        const buttons = [...menu.querySelectorAll('button')];
        buttons.find(button => button.textContent?.trim() === 'Settings…')!.click();
        buttons.find(button => button.textContent?.trim() === 'Exit')!.click();
        expect(hidePopover).toHaveBeenCalledTimes(2);
        expect(requests).toEqual(['settings', 'exit']);
    });
});
