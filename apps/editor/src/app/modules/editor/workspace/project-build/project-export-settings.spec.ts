import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {vi} from 'vitest';
import type {EditorCommand, EditorSnapshot, ProjectData} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {SceneEditingService} from '../scene-editing.service';
import {ProjectExportSettings} from './project-export-settings';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), isTauri: vi.fn(() => true)}));

const project: ProjectData = {
    schema_version: 1, name: 'Fixture', startup_scene_id: 'level',
    scenes: [{id: 'level', asset_path: 'scenes/level.json'}],
    fixed_hz: 60, max_catchup_steps: 8, behaviors: [], behavior_definitions: [],
};

describe('Game Export Settings', () => {
    const prototype = HTMLDialogElement.prototype;
    const originalShow = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const originalClose = Object.getOwnPropertyDescriptor(prototype, 'close');

    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {configurable: true, value(this: HTMLDialogElement) { this.setAttribute('open', ''); }});
        Object.defineProperty(prototype, 'close', {configurable: true, value(this: HTMLDialogElement) {
            this.removeAttribute('open'); this.dispatchEvent(new Event('close'));
        }});
    });
    afterAll(() => {
        if (originalShow) Object.defineProperty(prototype, 'showModal', originalShow);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (originalClose) Object.defineProperty(prototype, 'close', originalClose);
        else Reflect.deleteProperty(prototype, 'close');
    });

    async function setup(initial = project) {
        const snapshot = signal<Pick<EditorSnapshot, 'mode' | 'revision' | 'project'>>({mode: 'edit', revision: 5, project: initial});
        const error = signal<string | null>(null);
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type === 'set_project') snapshot.update(value => ({...value, project: command.project}));
        });
        TestBed.configureTestingModule({providers: [
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: vi.fn(async () => ({})), save: vi.fn()}},
            {provide: EditorService, useValue: {snapshot, nativeAvailable: true, workspaceGeneration: () => 2, execute}},
            {provide: ViewportEditorService, useValue: {state: () => ({workspace_generation: 9})}},
            {provide: SceneEditingService, useValue: {ready: () => true, error, withCommittedEdit: async (write: () => Promise<void>) => {
                try { await write(); return true; } catch (failure) { error.set(String(failure)); return false; }
            }}},
        ]});
        const fixture = TestBed.createComponent(ProjectExportSettings);
        await fixture.whenStable();
        expect(fixture.componentInstance.show()).toBe(true);
        await fixture.whenStable();
        const root = fixture.nativeElement as HTMLElement;
        const click = async (name: string) => {
            const button = [...root.querySelectorAll('button')].find(item => item.textContent?.trim() === name);
            expect(button, name).toBeDefined();
            button!.click();
            await fixture.whenStable();
        };
        return {root, click, snapshot, execute};
    }

    it('selects a project host and runtime file, then applies one revisioned project edit', async () => {
        const {click, snapshot, execute} = await setup();
        vi.mocked(invoke).mockResolvedValueOnce('build/host.exe').mockResolvedValueOnce('config/settings.json');
        await click('Browse…');
        expect(invoke).toHaveBeenCalledWith('editor_choose_export_file', {expectedGeneration: 9, host: true});
        await click('Choose Runtime File…');
        expect(invoke).toHaveBeenCalledWith('editor_choose_export_file', {expectedGeneration: 9, host: false});
        expect(execute).not.toHaveBeenCalled();
        await click('Apply');
        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project', project: snapshot().project}, 2, 5);
        expect(snapshot().project.export).toEqual({host: 'build/host.exe', runtime_files: [{source: 'config/settings.json', destination: 'settings.json'}]});
    });

    it('returns a configured project to the stock Player and retains its extra files', async () => {
        const config = {host: 'host.exe', runtime_files: [{source: 'extra.json', destination: 'data/extra.json'}]};
        const {click, snapshot} = await setup({...project, export: config});
        await click('Use Stock Player');
        await click('Apply');
        expect(snapshot().project.export).toEqual({...config, host: null});
    });

    it('keeps a stale draft open instead of overwriting newer project settings', async () => {
        const {root, click, snapshot, execute} = await setup();
        vi.mocked(invoke).mockResolvedValueOnce('build/host.exe');
        await click('Browse…');
        snapshot.update(value => ({...value, revision: 6, project: {...project, export: {host: 'other.exe'}}}));
        await click('Apply');
        expect(execute).not.toHaveBeenCalled();
        expect(root.querySelector('dialog[open]')).not.toBeNull();
        expect(root.querySelector('[role=alert]')?.textContent).toContain('Export settings changed');
    });
});
