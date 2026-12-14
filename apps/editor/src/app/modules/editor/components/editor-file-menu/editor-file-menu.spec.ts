import {ComponentFixture, TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {type RecentProject, RecentProjectsService} from '../../../../core/project/recent-projects.service';

import {EditorFileMenu} from './editor-file-menu';

describe('EditorFileMenu', () => {
    const capabilities = signal({demo_project: false});
    const projects = signal<readonly RecentProject[]>([]);
    let component: EditorFileMenu;
    let fixture: ComponentFixture<EditorFileMenu>;

    beforeEach(async () => {
        capabilities.set({demo_project: false});
        projects.set([]);
        await TestBed.configureTestingModule({
            imports: [EditorFileMenu],
            providers: [
                {provide: EditorService, useValue: {nativeAvailable: true, capabilities}},
                {provide: RecentProjectsService, useValue: {projects}},
            ],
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

    it('reopens the newest project or opens a selected recent project', async () => {
        const recent = Array.from({length: 10}, (_, index) => ({
            manifest: `D:/Projects/${index}/project.json`,
            name: `Project ${index}`,
            opened: 10 - index,
        }));
        projects.set(recent);
        fixture.componentRef.setInput('canOpen', true);
        await fixture.whenStable();
        const root = fixture.nativeElement as HTMLElement;
        const menu = root.querySelector<HTMLElement>('.file-menu')!;
        const hidePopover = vi.fn();
        Object.defineProperty(menu, 'hidePopover', {value: hidePopover});
        const requests: (string | void)[] = [];
        component.openProjectRequested.subscribe(path => requests.push(path));

        const reopen = [...menu.querySelectorAll('button')].find(button => button.textContent?.trim() === 'Reopen Last Project')!;
        const disclosure = menu.querySelector<HTMLDetailsElement>('.open-recent')!;
        expect(disclosure.open).toBe(false);
        disclosure.open = true;
        const entries = [...disclosure.querySelectorAll<HTMLButtonElement>('li button')];
        expect(entries.map(entry => entry.title)).toEqual(recent.map(project => project.manifest));
        reopen.click();
        entries[9].click();
        expect(requests).toEqual([recent[0].manifest, recent[9].manifest]);
        expect(hidePopover).toHaveBeenCalledTimes(2);

        fixture.componentRef.setInput('canOpen', false);
        await fixture.whenStable();
        expect([reopen, ...entries].every(button => button.disabled)).toBe(true);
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
