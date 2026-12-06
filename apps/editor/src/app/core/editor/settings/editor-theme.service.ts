import {DOCUMENT, inject, provideAppInitializer, Service, signal} from '@angular/core';

export const EDITOR_THEMES = [
    {id: 'workbench', label: 'Workbench'},
    {id: 'graphite', label: 'Graphite (Classic)'},
] as const;

export type EditorThemeId = typeof EDITOR_THEMES[number]['id'];

export const EDITOR_DENSITIES = [
    {id: 'compact', label: 'Compact'},
    {id: 'standard', label: 'Standard'},
    {id: 'comfortable', label: 'Comfortable'},
] as const;

export type EditorDensity = typeof EDITOR_DENSITIES[number]['id'];

const THEME_STORAGE_KEY = 'game-engine.editor.theme';
const DENSITY_STORAGE_KEY = 'game-engine.editor.density';
const DEFAULT_THEME: EditorThemeId = 'workbench';

function isEditorTheme(value: string | null | undefined): value is EditorThemeId {
    return EDITOR_THEMES.some(({id}) => id === value);
}

function isDensity(value: string | null | undefined): value is EditorDensity {
    return EDITOR_DENSITIES.some(({id}) => id === value);
}

function readPreference<T extends string>(window: Window | null, key: string, valid: (value: string | null | undefined) => value is T, fallback: T): T {
    try {
        const saved = window?.localStorage.getItem(key);
        if (valid(saved)) return saved;
    } catch {
        // A WebView or browser can disable storage.
    }
    return fallback;
}

/** A local appearance preference shared by the editor and component workbench. */
@Service()
export class EditorThemeService {
    private readonly document = inject(DOCUMENT);
    private readonly current = signal(readPreference(this.document.defaultView, THEME_STORAGE_KEY, isEditorTheme, DEFAULT_THEME));
    private readonly currentDensity = signal(readPreference(this.document.defaultView, DENSITY_STORAGE_KEY, isDensity, 'compact'));
    readonly theme = this.current.asReadonly();
    readonly density = this.currentDensity.asReadonly();

    constructor() {
        this.document.documentElement.dataset['theme'] = this.current();
        this.document.documentElement.dataset['density'] = this.currentDensity();
    }

    setTheme(theme: string): void {
        if (!isEditorTheme(theme) || theme === this.current()) return;
        this.current.set(theme);
        this.document.documentElement.dataset['theme'] = theme;
        this.save(THEME_STORAGE_KEY, theme);
    }

    setDensity(value: string): void {
        if (!isDensity(value) || value === this.currentDensity()) return;
        this.currentDensity.set(value);
        this.document.documentElement.dataset['density'] = value;
        this.save(DENSITY_STORAGE_KEY, value);
    }

    private save(key: string, value: string): void {
        try {
            this.document.defaultView?.localStorage.setItem(key, value);
        } catch {
            // The selection still applies for this session.
        }
    }
}

export function provideEditorTheme() {
    return provideAppInitializer(() => {
        inject(EditorThemeService);
    });
}
