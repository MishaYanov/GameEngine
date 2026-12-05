import {DOCUMENT, inject, Service, signal} from '@angular/core';

export interface RecentProject {
    readonly manifest: string;
    readonly name: string;
    readonly opened: number;
    readonly thumbnail?: string;
}

const STORAGE_KEY = 'game-engine.editor.recent-projects';
const LIMIT = 10;
const MAX_THUMBNAIL_LENGTH = 96 * 1024;

function identity(path: string): string {
    // Keep the picked path for native access, but collapse Windows spelling variations.
    return /^(?:[a-z]:[\\/]|\\\\)/i.test(path)
        ? path.replaceAll('/', '\\').toLowerCase()
        : path;
}

function validThumbnail(value: unknown): value is string {
    return typeof value === 'string' && value.length <= MAX_THUMBNAIL_LENGTH &&
        /^data:image\/png;base64,[a-z\d+/]+=*$/i.test(value);
}

function validProject(value: unknown): value is RecentProject {
    if (!value || typeof value !== 'object') return false;
    const row = value as Partial<RecentProject>;
    return typeof row.manifest === 'string' && !!row.manifest.trim() &&
        typeof row.name === 'string' && !!row.name.trim() &&
        typeof row.opened === 'number' && Number.isFinite(new Date(row.opened).valueOf()) &&
        (row.thumbnail === undefined || validThumbnail(row.thumbnail));
}

function read(window: Window | null): readonly RecentProject[] {
    try {
        const saved: unknown = JSON.parse(window?.localStorage.getItem(STORAGE_KEY) ?? '[]');
        if (Array.isArray(saved)) return saved.filter(validProject).slice(0, LIMIT);
    } catch {
        // Unavailable or damaged WebView preferences must never prevent opening a project.
    }
    return [];
}

@Service()
export class RecentProjectsService {
    private readonly window = inject(DOCUMENT).defaultView;
    private readonly history = signal(read(this.window));
    readonly projects = this.history.asReadonly();

    remember(manifest: string, name: string, thumbnail: Promise<string | null>): void {
        const project: RecentProject = {manifest, name, opened: Date.now()};
        this.save([project, ...this.excluding(manifest)].slice(0, LIMIT));
        void thumbnail.then(image => {
            // A delayed preview may arrive after removal or another open of the same file.
            if (!validThumbnail(image) || !this.history().includes(project)) return;
            this.save(this.history().map(item => item === project ? {...project, thumbnail: image} : item));
        }).catch(() => undefined);
    }

    forget(manifest: string): void {
        this.save(this.excluding(manifest));
    }

    private excluding(manifest: string): RecentProject[] {
        const key = identity(manifest);
        return this.history().filter(project => identity(project.manifest) !== key);
    }

    private save(projects: readonly RecentProject[]): void {
        this.history.set(projects);
        try {
            this.window?.localStorage.setItem(STORAGE_KEY, JSON.stringify(projects));
        } catch {
            // Keep history for this session when persistence is disabled or full.
        }
    }
}
