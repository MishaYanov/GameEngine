import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {readBookmarks, ViewBookmarks} from './view-bookmarks';

const bookmark = {
    scene_id: 'hall', plane: 'xz', projection: 'orthographic', pivot: [1, 2, 3], yaw: 1, pitch: 0,
    distance: 22, ortho_height: 17, vertical_fov: 1, near: 0.1, far: 100,
};

it('restores only well-formed unique bookmarks per scene', () => {
    const entry = {name: 'Stairs', view: bookmark};
    expect(readBookmarks({entries: [entry, entry, null, {...entry, name: 'Invalid', view: {...bookmark, distance: -1}}]}))
        .toEqual({entries: [entry]});
});

it('uses the native generation and never applies another scene’s view', () => {
    const snapshot = signal({active_scene_id: 'hall'});
    const action = vi.fn(async () => undefined);
    TestBed.configureTestingModule({providers: [
        ViewBookmarks, {provide: EditorComponentService, useValue: {connectConfig: vi.fn()}},
        {provide: EditorService, useValue: {snapshot, playing: () => false, workspaceGeneration: () => 2}},
        {provide: ViewportEditorService, useValue: {
            state: () => ({workspace_generation: 52, settings: {view: 'scene'}, bookmark}),
            authoringGesture: () => false, pending: () => 0, action,
        }},
    ]});
    const views = TestBed.inject(ViewBookmarks);
    expect(views.save(' Stairs ')).toBe(true);
    views.visit('Stairs');
    expect(action).toHaveBeenCalledWith({type: 'restore_bookmark', expected_generation: 52, bookmark});
    snapshot.set({active_scene_id: 'yard'});
    expect(views.entries()).toEqual([]);
    views.visit('Stairs');
    expect(action).toHaveBeenCalledTimes(1);
});
