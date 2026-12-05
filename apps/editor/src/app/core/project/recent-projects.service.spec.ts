import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {RecentProjectsService} from './recent-projects.service';

describe('Recent projects', () => {
    const key = 'game-engine.editor.recent-projects';
    const image = 'data:image/png;base64,AA==';

    afterEach(() => {
        vi.restoreAllMocks();
        localStorage.removeItem(key);
    });

    it('persists the last ten successful opens and merges alternate Windows path spelling', async () => {
        const recent = TestBed.inject(RecentProjectsService);
        for (let i = 0; i < 12; i++) recent.remember('D:/Games/' + i + '/project.json', 'World ' + i, Promise.resolve(null));
        recent.remember('d:\\games\\10\\project.json', 'Renamed', Promise.resolve(image));
        await Promise.resolve();
        TestBed.resetTestingModule();
        const reloaded = TestBed.inject(RecentProjectsService);
        expect(reloaded.projects().length).toBe(10);
        expect(reloaded.projects()[0]).toMatchObject({name: 'Renamed', thumbnail: image});
        expect(reloaded.projects()[1].name).toBe('World 11');
        reloaded.forget('D:/Games/10/project.json');
        expect(reloaded.projects()[0].name).toBe('World 11');
    });

    it('ignores damaged storage, external images and late previews from previous opens', async () => {
        localStorage.setItem(key, '[null, {"manifest":"x","name":"Bad","opened":0,"thumbnail":"https://example.com"}]');
        const recent = TestBed.inject(RecentProjectsService);
        expect(recent.projects()).toEqual([]);
        recent.remember('world', 'Old', Promise.resolve(image));
        recent.remember('world', 'New', Promise.resolve('data:text/plain;base64,AA=='));
        recent.remember('removed', 'Removed', Promise.resolve(image));
        recent.forget('removed');
        await Promise.resolve();
        expect(recent.projects().length).toBe(1);
        expect(recent.projects()[0].name).toBe('New');
        expect(recent.projects()[0].thumbnail).toBeUndefined();
    });

    it('keeps local opens available if storage and thumbnail generation fail', async () => {
        vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => {throw new Error('Storage disabled');});
        const recent = TestBed.inject(RecentProjectsService);
        recent.remember('world', 'My world', Promise.reject(new Error('No preview')));
        await Promise.resolve();
        expect(recent.projects()[0].name).toBe('My world');
    });
});
