import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {SaveFileReport} from '../../../../core/editor/document-persistence.models';
import type {EditorSnapshot} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {AnimationWorkspaceService} from '../animation/animation-workspace.service';
import {AnimatorWorkspaceService} from '../animator/animator-workspace.service';
import {ControlGraphWorkspaceService} from '../control-graph/control-graph-workspace.service';
import {SceneEditingService} from '../scene-editing.service';
import {UiEditorService} from '../ui-editor/ui-editor.service';
import {WorkspaceDraftReview} from '../workspace-draft-review';
import {WorkspaceToolbar} from './workspace-toolbar';

function deferred() {
    let resolve!: (value: boolean) => void;
    const promise = new Promise<boolean>(finish => {
        resolve = finish;
    });
    return {resolve, promise};
}

function assetDraft() {
    const dirty = signal(false);
    const error = signal<string | null>(null);
    const save = vi.fn(async () => {
        dirty.set(false);
        return true;
    });
    return {dirty, error, save};
}

async function setup(
    reviewPlay: () => Promise<boolean>,
    withCommittedEdit = vi.fn(async (action: () => Promise<void>) => {
        await action();
        return true;
    }),
) {
    const snapshot = signal<Pick<EditorSnapshot, 'mode' | 'transaction' | 'active_scene_id' | 'scenes' | 'revision' | 'can_undo' | 'can_redo'>>({
        mode: 'edit', transaction: null, active_scene_id: 'main', revision: 7, can_undo: false, can_redo: false,
        scenes: [
            {id: 'main', asset_path: 'scenes/main.json', loaded: true, dirty: false},
            {id: 'other', asset_path: 'scenes/other.json', loaded: true, dirty: false},
        ],
    });
    const generation = signal(2);
    const execute = vi.fn(async () => undefined);
    const dirty = signal(false);
    const hasChanges = signal(false);
    const editError = signal<string | null>(null);
    const savedFiles = signal<readonly SaveFileReport[]>([]);
    const save = vi.fn(async () => undefined);
    const saveScene = vi.fn(async () => undefined);
    const animatorDirty = signal(false);
    const animationDirty = signal(false);
    const saveAnimation = vi.fn(async () => false);
    const saveAnimator = vi.fn(async () => {
        animatorDirty.set(false);
        return true;
    });
    const gameUi = {...assetDraft(), asset: () => ({path: 'screens/hud.ui.json'})};
    const controlsGraph = {
        ...assetDraft(), asset: () => null, destination: signal('controls/player.controls.json'),
        issues: signal<readonly {message: string}[]>([]),
    };
    const clearSaveReport = vi.fn(() => savedFiles.set([]));
    TestBed.configureTestingModule({
        providers: [
            WorkspaceDraftReview,
            {provide: UiEditorService, useValue: gameUi},
            {provide: ControlGraphWorkspaceService, useValue: controlsGraph},
            {provide: AnimationWorkspaceService, useValue: {
                hasDirty: animationDirty, draftPath: () => null, saveDraft: saveAnimation,
                saveError: () => 'Choose a filename for the clip.',
            }},
            {provide: AnimatorWorkspaceService, useValue: {
                dirty: animatorDirty, save: saveAnimator, error: () => null,
                document: () => ({asset: {path: 'animations/castle.animator.json'}}),
            }},
            {
                provide: EditorService, useValue: {
                    nativeAvailable: true, snapshot, workspaceGeneration: generation,
                    busy: () => false, playing: () => snapshot().mode === 'play', savedFiles, execute,
                    dirty, selection: () => [], save: saveScene, saveAll: save, clearSaveReport,
                }
            },
            {provide: SceneEditingService, useValue: {ready: () => true, hasChanges, error: editError, withCommittedEdit}},
        ]
    });
    TestBed.inject(WorkspaceDraftReview).setReviewers([reviewPlay]);
    const fixture = TestBed.createComponent(WorkspaceToolbar);
    fixture.componentRef.setInput('sceneActionsVisible', false);
    const selectView = vi.fn();
    fixture.componentInstance.viewSelected.subscribe(selectView);
    await fixture.whenStable();
    const root = fixture.nativeElement as HTMLElement;
    const play = () => root.querySelector<HTMLButtonElement>('.play-action')!.click();
    return {
        fixture,
        root,
        snapshot,
        generation,
        execute,
        selectView,
        play,
        withCommittedEdit,
        dirty,
        hasChanges,
        editError,
        savedFiles,
        save,
        saveScene,
        animatorDirty,
        saveAnimator,
        animationDirty,
        saveAnimation,
        gameUi,
        controlsGraph,
        clearSaveReport
    };
}


describe('Workspace Toolbar presentation', () => {
    it('keeps compact edit actions accessible and announces the authoritative save state', async () => {
        const {
            fixture,
            root,
            dirty,
            snapshot,
            save,
            savedFiles,
            clearSaveReport,
            execute
        } = await setup(async () => true);
        fixture.componentRef.setInput('sceneActionsVisible', true);
        await fixture.whenStable();

        const action = (name: string) => root.querySelector<HTMLButtonElement>(`button[aria-label="${name}"]`)!;
        expect(action('Save Scene').querySelector('editor-icon')).not.toBeNull();
        expect(action('Save Scene').title).toContain('Ctrl/Cmd + S');
        expect(action('Save Scene').disabled).toBe(true);
        expect(action('Undo').disabled).toBe(true);
        expect(action('Undo').title).toContain('History is at the oldest edit');
        expect(action('Redo').getAttribute('aria-keyshortcuts')).toContain('Control+Shift+Z');
        expect(action('Duplicate').disabled).toBe(true);
        expect(action('Delete').getAttribute('aria-keyshortcuts')).toBe('Delete');
        expect(action('Frame Selection')).toBeNull();
        expect(action('Commands').getAttribute('aria-haspopup')).toBe('dialog');

        dirty.set(true);
        snapshot.update(current => ({...current, can_undo: true}));
        await fixture.whenStable();
        expect(root.querySelector('.save-state')?.textContent?.trim()).toBe('Unsaved changes');
        expect(action('Save All').disabled).toBe(false);
        action('Save All').click();
        await fixture.whenStable();
        expect(save).toHaveBeenCalledOnce();

        savedFiles.set([{path: 'scenes/maze.json', outcome: 'conflict', message: 'The file changed on disk.'}]);
        await fixture.whenStable();
        const summary = root.querySelector<HTMLButtonElement>('.save-summary')!;
        expect(summary.textContent?.trim()).toBe('1 file needs attention');
        expect(summary.getAttribute('popovertarget')).toBe('workspace-save-results');
        expect(root.querySelector('#workspace-save-results')?.textContent).toContain('scenes/maze.json');
        root.querySelector<HTMLButtonElement>('#workspace-save-results button')!.click();
        await fixture.whenStable();
        expect(clearSaveReport).toHaveBeenCalledOnce();
        expect(root.querySelector('#workspace-save-results')).toBeNull();
        expect(document.activeElement).toBe(root.querySelector('.play-action'));

        action('Undo').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'undo'});
    });

    it('only offers a single simulation tick while paused', async () => {
        const {fixture, root, snapshot, execute} = await setup(async () => true);
        const step = () => root.querySelector<HTMLButtonElement>('[aria-label="Step one tick"]');
        snapshot.update(current => ({...current, mode: 'play', paused: false}));
        await fixture.whenStable();
        expect(step()).toBeNull();
        snapshot.update(current => ({...current, paused: true}));
        await fixture.whenStable();
        step()!.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'step_play'}, 2, snapshot().revision);
    });

    it('keeps one preview control while switching between Play and Stop', async () => {
        const {fixture, root, snapshot, execute} = await setup(async () => true);
        const button = root.querySelector<HTMLButtonElement>('.play-action')!;
        expect(button.textContent?.trim()).toBe('Play');
        snapshot.update(current => ({...current, mode: 'play'}));
        await fixture.whenStable();
        expect(root.querySelector('.play-action')).toBe(button);
        expect(button.textContent?.trim()).toBe('Stop');
        button.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledWith({type: 'stop_play'});
    });
});

describe('Workspace Toolbar saving', () => {
    it('saves a changed HUD or a new Controls Graph even when the scene and project are clean', async () => {
        const {fixture, root, save, saveScene, gameUi, controlsGraph} = await setup(async () => true);
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        for (const [draft, path] of [[gameUi, gameUi.asset().path], [controlsGraph, controlsGraph.destination()]] as const) {
            draft.dirty.set(true);
            await fixture.whenStable();
            expect(root.querySelector('.save-state')?.textContent?.trim()).toBe('Unsaved changes');
            expect(saveAll.disabled).toBe(false);
            expect(fixture.componentInstance.canPerform('save')).toBe(false);
            saveAll.click();
            await fixture.whenStable();
            expect(draft.save).toHaveBeenCalledOnce();
            expect(saveAll.disabled).toBe(true);
            expect(root.querySelector('#workspace-save-results')?.textContent).toContain(path + ' · Saved');
        }
        expect(save).not.toHaveBeenCalled();
        expect(saveScene).not.toHaveBeenCalled();
    });

    it('keeps a conflicting HUD dirty while saving the independent Controls Graph', async () => {
        const {fixture, root, gameUi, controlsGraph} = await setup(async () => true);
        gameUi.dirty.set(true);
        gameUi.error.set('Asset changed after opening; reopen it before saving');
        gameUi.save.mockResolvedValueOnce(false);
        controlsGraph.dirty.set(true);
        await fixture.whenStable();
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        saveAll.click();
        await fixture.whenStable();
        expect(gameUi.save).toHaveBeenCalledBefore(controlsGraph.save);
        expect(saveAll.disabled).toBe(false);
        const report = root.querySelector('#workspace-save-results')?.textContent;
        expect(report).toContain('screens/hud.ui.json · Changed on disk');
        expect(report).toContain(gameUi.error());
        expect(report).toContain('controls/player.controls.json · Saved');
        saveAll.click();
        await fixture.whenStable();
        expect(controlsGraph.save).toHaveBeenCalledOnce();
        expect(saveAll.disabled).toBe(true);
        expect(root.querySelector('.save-summary')?.textContent).toContain('1 file saved');
    });

    it('reports a rejected UI save and a pathless invalid graph separately', async () => {
        const {fixture, root, gameUi, controlsGraph} = await setup(async () => true);
        gameUi.dirty.set(true);
        gameUi.save.mockRejectedValueOnce(new Error('Disk full'));
        controlsGraph.dirty.set(true);
        controlsGraph.destination.set('');
        controlsGraph.issues.set([{message: 'Add at least one intent or Animator output.'}]);
        controlsGraph.save.mockResolvedValueOnce(false);
        await fixture.whenStable();
        root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!.click();
        await fixture.whenStable();
        expect(root.querySelector('.save-summary')?.textContent).toContain('2 files need attention');
        const report = root.querySelector('#workspace-save-results')?.textContent;
        expect(report).toContain('screens/hud.ui.json · Could not save');
        expect(report).toContain('Disk full');
        expect(report).toContain('Controls Graph · Could not save');
        expect(report).toContain(controlsGraph.issues()[0].message);
    });

    it.each(['project', 'scene'])('stops Save All when the %s changes during a HUD save', async changed => {
        const {fixture, root, gameUi, controlsGraph, generation, snapshot} = await setup(async () => true);
        const pending = deferred();
        gameUi.dirty.set(true);
        gameUi.save.mockReturnValueOnce(pending.promise);
        controlsGraph.dirty.set(true);
        await fixture.whenStable();
        root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!.click();
        await vi.waitFor(() => expect(gameUi.save).toHaveBeenCalledOnce());
        expect(fixture.componentInstance.dispatch('saveAll')).toBe(false);
        if (changed === 'project') generation.set(3);
        else snapshot.update(current => ({...current, active_scene_id: 'other'}));
        pending.resolve(true);
        await fixture.whenStable();
        expect(controlsGraph.save).not.toHaveBeenCalled();
        expect(root.querySelector('#workspace-save-results')).toBeNull();
    });

    it('saves Animator and scene changes from a non-Scene workspace', async () => {
        const {fixture, root, dirty, animatorDirty, saveAnimator, save} = await setup(async () => true);
        animatorDirty.set(true);
        dirty.set(true);
        await fixture.whenStable();
        expect(root.querySelector('[aria-label="Save Scene"]')).toBeNull();
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        expect(saveAll.disabled).toBe(false);
        saveAll.click();
        await fixture.whenStable();
        expect(save).toHaveBeenCalledBefore(saveAnimator);
        expect(save).toHaveBeenCalledOnce();
    });

    it('reports a pathless clip and a scene conflict while saving an independent Animator', async () => {
        const {fixture, root, dirty, savedFiles, save, animatorDirty, saveAnimator,
            animationDirty, saveAnimation} = await setup(async () => true);
        dirty.set(true);
        animationDirty.set(true);
        animatorDirty.set(true);
        save.mockImplementationOnce(async () => {
            savedFiles.set([{path: 'scenes/other.json', outcome: 'conflict', message: 'The file changed on disk.'}]);
        });
        await fixture.whenStable();
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        saveAll.click();
        await fixture.whenStable();

        expect(save).toHaveBeenCalledBefore(saveAnimation);
        expect(saveAnimation).toHaveBeenCalledBefore(saveAnimator);
        expect(saveAll.disabled).toBe(false);
        const report = root.querySelector('#workspace-save-results')?.textContent ?? '';
        expect(report).toContain('scenes/other.json · Changed on disk');
        expect(report).toContain('Animation Clip · Could not save');
        expect(report).toContain('Choose a filename for the clip.');
        expect(report).toContain('animations/castle.animator.json · Saved');
    });

    it('keeps the disk save pending until the terrain preview is resolved', async () => {
        const {fixture, root, dirty, save} = await setup(async () => true);
        dirty.set(true);
        fixture.componentRef.setInput('terrainStrokeActive', true);
        await fixture.whenStable();
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        expect(saveAll.disabled).toBe(true);
        expect(saveAll.title).toContain('Commit or cancel the terrain stroke');
        expect(save).not.toHaveBeenCalled();
        fixture.componentRef.setInput('terrainStrokeActive', false);
        await fixture.whenStable();
        saveAll.click();
        await fixture.whenStable();
        expect(save).toHaveBeenCalledOnce();
    });

    it('limits Save Scene to changes in the active scene or its pending edit', async () => {
        const {fixture, root, snapshot, dirty, hasChanges, saveScene} = await setup(async () => true);
        fixture.componentRef.setInput('sceneActionsVisible', true);
        dirty.set(true); // A dirty manifest can make the whole workspace dirty.
        await fixture.whenStable();

        const activeSave = root.querySelector<HTMLButtonElement>('[aria-label="Save Scene"]')!;
        const saveAll = root.querySelector<HTMLButtonElement>('[aria-label="Save All"]')!;
        expect(activeSave.disabled).toBe(true);
        expect(saveAll.disabled).toBe(false);

        snapshot.update(current => ({
            ...current, scenes: current.scenes.map(scene => ({...scene, dirty: scene.id === 'other'})),
        }));
        await fixture.whenStable();
        expect(activeSave.disabled).toBe(true);
        expect(saveAll.disabled).toBe(false);
        expect(fixture.componentInstance.dispatch('save')).toBe(false);
        expect(saveScene).not.toHaveBeenCalled();

        snapshot.update(current => ({...current, active_scene_id: 'other'}));
        await fixture.whenStable();
        expect(activeSave.disabled).toBe(false);
        expect(fixture.componentInstance.dispatch('save')).toBe(true);
        await fixture.whenStable();
        expect(saveScene).toHaveBeenCalledOnce();

        dirty.set(false);
        snapshot.update(current => ({...current, scenes: current.scenes.map(scene => ({...scene, dirty: false}))}));
        hasChanges.set(true);
        await fixture.whenStable();
        expect(activeSave.disabled).toBe(false);
        expect(saveAll.disabled).toBe(false);
    });

    it('shows a caught scene-save conflict in the toolbar itself and clears it on a successful retry', async () => {
        const {fixture, root, hasChanges, editError, saveScene, withCommittedEdit} = await setup(async () => true);
        fixture.componentRef.setInput('sceneActionsVisible', true);
        hasChanges.set(true);
        saveScene.mockRejectedValueOnce('The scene file changed on disk.');
        withCommittedEdit.mockImplementation(async run => {
            try {
                await run();
                return true;
            } catch (error) {
                editError.set(String(error));
                return false;
            }
        });
        await fixture.whenStable();

        const save = root.querySelector<HTMLButtonElement>('[aria-label="Save Scene"]')!;
        save.click();
        await fixture.whenStable();
        expect(root.querySelector('[role="alert"]')?.textContent?.trim()).toBe('The scene file changed on disk.');
        expect(root.querySelector('[role="alert"]')?.closest('[data-viewport-tool]')).not.toBeNull();
        expect(root.querySelector('.workspace-actions [role="alert"]')).toBeNull();
        expect(root.querySelector('button[aria-label="Dismiss error"]')).not.toBeNull();

        save.click();
        await fixture.whenStable();
        expect(saveScene).toHaveBeenCalledTimes(2);
        expect(root.querySelector('[role="alert"]')).toBeNull();
    });
});

describe('Workspace Toolbar Play review', () => {
    it.each(['project', 'scene'])('drops a deferred Play request when the %s changes during review', async changed => {
        const review = deferred();
        const reviewPlay = vi.fn(() => review.promise);
        const {fixture, snapshot, generation, execute, selectView, play, withCommittedEdit} = await setup(reviewPlay);

        play();
        expect(reviewPlay).toHaveBeenCalledTimes(1);
        if (changed === 'project') generation.set(3);
        else snapshot.update(current => ({...current, active_scene_id: 'other'}));
        review.resolve(true);
        await fixture.whenStable();

        expect(withCommittedEdit).not.toHaveBeenCalled();
        expect(execute).not.toHaveBeenCalled();
        expect(selectView).not.toHaveBeenCalled();
    });

    it('checks the Play target after waiting for an outstanding scene edit', async () => {
        const committed = deferred();
        const withCommittedEdit = vi.fn(async (action: () => Promise<void>) => {
            await committed.promise;
            await action();
            return true;
        });
        const {fixture, snapshot, execute, selectView, play} = await setup(async () => true, withCommittedEdit);

        play();
        await vi.waitFor(() => expect(withCommittedEdit).toHaveBeenCalledOnce());
        snapshot.update(current => ({...current, active_scene_id: 'other'}));
        committed.resolve(true);
        await fixture.whenStable();

        expect(execute).not.toHaveBeenCalled();
        expect(selectView).not.toHaveBeenCalled();
    });

    it('starts Play with the current revision after saving a timeline in the same scene', async () => {
        const review = deferred();
        const {fixture, snapshot, execute, selectView, play} = await setup(() => review.promise);

        play();
        snapshot.update(current => ({...current, revision: 8}));
        review.resolve(true);
        await fixture.whenStable();

        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'start_play'}, 2, 8);
        expect(selectView).toHaveBeenCalledExactlyOnceWith('game-preview');
    });
});
