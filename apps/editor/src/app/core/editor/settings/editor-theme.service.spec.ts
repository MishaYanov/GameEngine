import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorThemeService, provideEditorTheme} from './editor-theme.service';

const storageKey = 'game-engine.editor.theme';

describe('Editor appearance preference', () => {
    const root = document.documentElement;
    const window = document.defaultView!;

    afterEach(() => {
        vi.restoreAllMocks();
        window.localStorage.removeItem(storageKey);
        window.localStorage.removeItem('game-engine.editor.density');
        delete root.dataset['theme'];
        delete root.dataset['density'];
    });

    it('applies a saved theme at startup and keeps later choices across app instances', () => {
        window.localStorage.setItem(storageKey, 'graphite');
        TestBed.configureTestingModule({providers: [provideEditorTheme()]});
        const themes = TestBed.inject(EditorThemeService);
        expect(root.dataset['theme']).toBe('graphite');

        themes.setTheme('workbench');
        TestBed.resetTestingModule();

        expect(TestBed.inject(EditorThemeService).theme()).toBe('workbench');
        expect(root.dataset['theme']).toBe('workbench');
        expect(window.localStorage.getItem(storageKey)).toBe('workbench');
    });

    it('falls back to Workbench when a saved theme is unknown and ignores invalid choices', () => {
        window.localStorage.setItem(storageKey, 'removed-theme');
        const themes = TestBed.inject(EditorThemeService);
        themes.setTheme('removed-theme');
        expect(themes.theme()).toBe('workbench');
        expect(root.dataset['theme']).toBe('workbench');
    });

    it('keeps density independent of the theme, including across restarts', () => {
        const preferences = TestBed.inject(EditorThemeService);
        expect(preferences.density()).toBe('compact');
        preferences.setDensity('comfortable');
        preferences.setTheme('graphite');
        preferences.setDensity('unknown');
        expect(root.dataset['density']).toBe('comfortable');
        TestBed.resetTestingModule();
        expect(TestBed.inject(EditorThemeService).density()).toBe('comfortable');
    });

    it('applies a theme for the session when storage is unavailable', () => {
        vi.spyOn(window, 'localStorage', 'get').mockImplementation(() => {
            throw new DOMException('Storage is unavailable', 'SecurityError');
        });
        const themes = TestBed.inject(EditorThemeService);
        expect(themes.theme()).toBe('workbench');
        themes.setTheme('graphite');
        themes.setDensity('comfortable');
        expect(root.dataset['density']).toBe('comfortable');
        expect(root.dataset['theme']).toBe('graphite');
    });
});
