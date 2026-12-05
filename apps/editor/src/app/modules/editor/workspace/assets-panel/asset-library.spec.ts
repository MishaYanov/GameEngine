import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';
import {AssetLibrary} from './asset-library';

describe('AssetLibrary startup', () => {
    it('retains edits made before the project identity arrives, without carrying them into another project', () => {
        const scope = signal<string | false | undefined>(undefined);
        const generation = signal(1);
        const key = 'game-engine.assets.v1.startup-test';
        localStorage.setItem(key, JSON.stringify({favorites: ['saved'], collections: [{name: 'Stone', ids: ['wall']}]}));
        try {
            TestBed.configureTestingModule({providers: [
                AssetLibrary,
                {provide: EditorService, useValue: {workspaceGeneration: generation}},
                {provide: WORKSPACE_LAYOUT_SCOPE, useValue: scope},
            ]});
            const library = TestBed.inject(AssetLibrary);
            library.update({tiles: false});
            library.favorite('new');
            library.create('Stone', 'tower');
            library.filter.set('favorites');
            scope.set(false);
            expect(library.state().tiles).toBe(false);
            scope.set('startup-test');
            TestBed.tick();
            expect(library.members()).toEqual(['new', 'saved']);
            expect(library.state().collections).toEqual([{name: 'Stone', ids: ['tower', 'wall']}]);
            expect(JSON.parse(localStorage.getItem(key)!).tiles).toBe(false);
            generation.set(2);
            scope.set(undefined);
            expect(library.state().tiles).toBe(true);
            expect(library.members()).toBeNull();
        } finally {
            localStorage.removeItem(key);
        }
    });
});
