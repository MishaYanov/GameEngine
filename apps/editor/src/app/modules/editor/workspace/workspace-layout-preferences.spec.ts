import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {EditorService} from '../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../core/editor/viewport-editor.service';
import {EditorComponentService} from '../../../shared/services/editor-component.service';
import {LayoutPreferencesService} from '../../../shared/services/layout-preferences.service';
import {LAYOUT_PREFERENCES_STORAGE, WORKSPACE_LAYOUT_SCOPE} from '../../../shared/services/layout-preferences-storage';
import {WORKSPACE_LAYOUT_SCOPE_PROVIDER, WorkspaceLayoutPreferences} from './workspace-layout-preferences';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn(), isTauri: vi.fn(() => true)}));

describe('Project layout identity', () => {
    const viewport = signal<{workspace_generation: number} | null>(null);
    const snapshot = signal<object | null>(null);
    const workspaceGeneration = signal(0);
    const identityA = 'a'.repeat(64);
    const identityB = 'b'.repeat(64);

    beforeEach(() => {
        viewport.set(null);
        snapshot.set(null);
        workspaceGeneration.set(0);
        vi.mocked(invoke).mockReset();
        TestBed.configureTestingModule({providers: [
            WORKSPACE_LAYOUT_SCOPE_PROVIDER,
            {provide: EditorService, useValue: {nativeAvailable: true, snapshot, workspaceGeneration}},
            {provide: ViewportEditorService, useValue: {state: viewport}},
        ]});
    });

    it('keeps appearance global before Open and ignores a retired project’s late reply', async () => {
        let finishFirst!: (scope: string) => void;
        vi.mocked(invoke)
            .mockImplementationOnce(() => new Promise(resolve => finishFirst = resolve))
            .mockResolvedValueOnce(identityB);
        const scope = TestBed.inject(WORKSPACE_LAYOUT_SCOPE);
        expect(scope()).toBeNull();
        snapshot.set({});
        viewport.set({workspace_generation: 4});
        workspaceGeneration.set(1);
        TestBed.tick();
        expect(scope()).toBeUndefined();
        expect(invoke).toHaveBeenCalledWith('editor_layout_preferences_project_scope', {workspaceGeneration: 4});
        workspaceGeneration.set(2);
        viewport.set({workspace_generation: 5});
        TestBed.tick();
        await vi.waitFor(() => expect(scope()).toBe(identityB));
        finishFirst(identityA);
        await Promise.resolve();
        expect(scope()).toBe(identityB);
    });

    it('falls back to read-only global defaults when no valid project identity can be resolved', async () => {
        vi.mocked(invoke).mockResolvedValue({unexpected: 'data'});
        const scope = TestBed.inject(WORKSPACE_LAYOUT_SCOPE);
        snapshot.set({});
        expect(scope()).toBe(false);
        viewport.set({workspace_generation: 4});
        TestBed.tick();
        await vi.waitFor(() => expect(scope()).toBe(false));
    });
});


describe('Workspace layout presets', () => {
    it('keeps early edits while resolving the project and drops them when switching projects', async () => {
        const snapshot = signal({});
        const workspaceGeneration = signal(1);
        const viewport = signal<{workspace_generation: number} | null>(null);
        vi.mocked(invoke).mockResolvedValueOnce('a'.repeat(64)).mockResolvedValueOnce('b'.repeat(64));
        TestBed.configureTestingModule({providers: [
            WORKSPACE_LAYOUT_SCOPE_PROVIDER, WorkspaceLayoutPreferences, EditorComponentService,
            {provide: EditorService, useValue: {nativeAvailable: true, snapshot, workspaceGeneration}},
            {provide: ViewportEditorService, useValue: {state: viewport}},
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {
                load: async () => ({schema_version: 1, components: {}}), save: async () => undefined,
            }},
        ]});
        const layout = TestBed.inject(WorkspaceLayoutPreferences);
        const scope = TestBed.inject(WORKSPACE_LAYOUT_SCOPE);
        TestBed.tick();
        await vi.waitFor(() => expect(TestBed.inject(EditorComponentService).initialized()).toBe(true));
        layout.show('assets');
        viewport.set({workspace_generation: 1});
        TestBed.tick();
        await vi.waitFor(() => expect(scope()).toBe('a'.repeat(64)));
        await vi.waitFor(() => expect(TestBed.inject(EditorComponentService).initialized()).toBe(true));
        expect(layout.assets()).toBe(true);
        viewport.set(null);
        TestBed.tick();
        expect(layout.assetsPinned()).toBe(false);
        layout.dismissAssets();
        expect(layout.assets()).toBe(false);
        layout.show('assets');
        layout.dock('assets', 'bottom');
        expect(layout.assetsPinned()).toBe(true);
        layout.dismissAssets();
        expect(layout.assets()).toBe(true);
        layout.pinAssets(false);
        layout.swapSides();
        workspaceGeneration.set(2);
        viewport.set({workspace_generation: 2});
        TestBed.tick();
        await vi.waitFor(() => expect(scope()).toBe('b'.repeat(64)));
        await vi.waitFor(() => expect(layout.assets()).toBe(false));
        expect(layout.reversed()).toBe(false);
    });

    it('restores the project preset and keeps compact side panels mutually exclusive', async () => {
        const scope = signal<string | null>('a'.repeat(64));
        const workspaceGeneration = signal(1);
        const save = vi.fn(async () => undefined);
        TestBed.configureTestingModule({providers: [
            WorkspaceLayoutPreferences, EditorComponentService,
            {provide: EditorService, useValue: {workspaceGeneration}},
            {provide: WORKSPACE_LAYOUT_SCOPE, useValue: scope},
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {
                load: async () => ({schema_version: 1, components: {
                    [`project:${scope()}:editor.workspace-view`]: {preset: 'focus'},
                }}),
                save,
            }},
        ]});
        const layout = TestBed.inject(WorkspaceLayoutPreferences);
        const preferences = TestBed.inject(LayoutPreferencesService);
        TestBed.tick();
        await vi.waitFor(() => expect(layout.preset()).toBe('focus'));
        expect(layout.hierarchy()).toBe(false);
        expect(layout.details()).toBe(false);
        expect(layout.assets()).toBe(false);
        layout.select('build');
        expect(layout.details()).toBe(true);
        layout.compact.set(true);
        expect(layout.hierarchy()).toBe(true);
        expect(layout.details()).toBe(false);
        layout.show('details');
        expect(layout.details()).toBe(true);
        expect(layout.hierarchy()).toBe(false);
        expect(layout.assets()).toBe(false);
        layout.toggle('assets');
        layout.swapSides();
        layout.setFourViews(true);
        layout.save('Lighting');
        layout.select('focus');
        expect(layout.reversed()).toBe(false);
        expect(layout.fourViews()).toBe(false);
        layout.restore(layout.saved()[0]);
        expect(layout.fourViews()).toBe(true);
        expect(layout.reversed()).toBe(true);
        expect(layout.assets()).toBe(true);
        layout.remove('Lighting');
        expect(layout.saved()).toEqual([]);
        layout.compact.set(false);
        expect(layout.hierarchy()).toBe(true);
        expect(layout.details()).toBe(true);
        layout.compact.set(true);
        expect(layout.hierarchy()).toBe(false);
        expect(layout.details()).toBe(true);
        TestBed.tick();
        await preferences.flush();
        expect(save).toHaveBeenCalledWith({schema_version: 1, components: {
            [`project:${scope()}:editor.workspace-view`]: {preset: 'build', fourViews: true, reversed: true, preferred: 'details', docks: {details: true, assets: true}, saved: []},
        }});
        workspaceGeneration.set(2);
        scope.set('b'.repeat(64));
        TestBed.tick();
        await vi.waitFor(() => expect(layout.details()).toBe(false));
        expect(layout.hierarchy()).toBe(true);
    });
});
