import {computed, effect, inject, Injectable, linkedSignal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';

interface Collection {
    readonly name: string;
    readonly ids: readonly string[];
}

interface Library {
    readonly favorites: readonly string[];
    readonly recent: readonly string[];
    readonly collections: readonly Collection[];
    readonly tiles: boolean;
    readonly size: number;
    readonly sidebar: boolean;
}

interface Identity {
    readonly generation: number;
    readonly storage: string | null;
}

interface LibraryState {
    readonly value: Library;
    readonly edits: Partial<Library> | null;
}

const empty: Library = {favorites: [], recent: [], collections: [], tiles: true, size: 128, sidebar: true};

function ids(value: unknown): readonly string[] {
    return Array.isArray(value) ? value.filter((item): item is string => typeof item === 'string') : [];
}

function read(key: string | null): Library {
    if (!key) return empty;
    try {
        const raw = JSON.parse(localStorage.getItem(key) ?? 'null') as Partial<Library> | null;
        if (!raw) return empty;
        const collections = Array.isArray(raw.collections)
            ? raw.collections.filter(item => typeof item?.name === 'string')
                .map(item => ({name: item.name, ids: ids(item.ids)})) : [];
        return {
            favorites: ids(raw.favorites), recent: ids(raw.recent).slice(0, 32), collections,
            tiles: raw.tiles !== false, sidebar: raw.sidebar !== false,
            size: typeof raw.size === 'number' ? Math.min(192, Math.max(72, raw.size)) : empty.size,
        };
    } catch {
        return empty;
    }
}

function toggle(list: readonly string[], id: string): readonly string[] {
    return list.includes(id) ? list.filter(value => value !== id) : [...list, id];
}

function write(key: string, value: Library): void {
    try {
        localStorage.setItem(key, JSON.stringify(value));
    } catch {
        // A session with storage disabled still supports browsing.
    }
}

// While the project identity is loading, nothing from its existing library is
// visible yet. Merge additions made during that interval with saved membership.
function restore(saved: Library, edits: Partial<Library>): Library {
    const union = (first: readonly string[], second: readonly string[]) => [...new Set([...first, ...second])];
    const collections = [...saved.collections];
    for (const addition of edits.collections ?? []) {
        const index = collections.findIndex(item => item.name.toLowerCase() === addition.name.toLowerCase());
        if (index < 0) collections.push(addition);
        else collections[index] = {...addition, ids: union(addition.ids, collections[index].ids)};
    }
    return {
        ...saved, ...edits, collections,
        favorites: union(edits.favorites ?? [], saved.favorites),
        recent: union(edits.recent ?? [], saved.recent).slice(0, 32),
    };
}

/** Keep personal browsing preferences out of authored project data and Undo. */
@Injectable()
export class AssetLibrary {
    private readonly editor = inject(EditorService);
    private readonly scope = inject(WORKSPACE_LAYOUT_SCOPE, {optional: true});
    private readonly key = computed(() => {
        const scope = this.scope?.();
        return {generation: this.editor.workspaceGeneration(), storage: typeof scope === 'string'
            ? 'game-engine.assets.v1.' + scope : null};
    }, {equal: (a, b) => a.generation === b.generation && a.storage === b.storage});
    private readonly saved = linkedSignal<Identity, LibraryState>({
        source: this.key,
        computation: (key, previous) => {
            const edits = previous?.source.generation === key.generation && previous.source.storage === null
                ? previous.value.edits : null;
            const saved = read(key.storage);
            return {value: edits ? restore(saved, edits) : saved, edits};
        },
    });
    readonly state = computed(() => this.saved().value);
    readonly filter = linkedSignal({source: this.editor.workspaceGeneration, computation: (): string | null => null});
    readonly members = computed(() => {
        const filter = this.filter();
        if (!filter) return null;
        if (filter === 'favorites') return this.state().favorites;
        if (filter === 'recent') return this.state().recent;
        return this.state().collections.find(item => 'collection:' + item.name === filter)?.ids ?? [];
    });

    constructor() {
        effect(() => {
            const key = this.key().storage;
            const {value, edits} = this.saved();
            if (key && edits) write(key, value);
        });
    }

    update(change: Partial<Library>): void {
        const key = this.key().storage;
        this.saved.update(current => ({
            value: {...current.value, ...change},
            edits: key ? null : {...current.edits, ...change},
        }));
        if (key) write(key, this.state());
    }

    visit(id: string): void {
        this.update({recent: [id, ...this.state().recent.filter(value => value !== id)].slice(0, 32)});
    }

    favorite(id: string): void {
        this.update({favorites: toggle(this.state().favorites, id)});
    }

    create(name: string, id: string): boolean {
        name = name.trim();
        const collections = this.state().collections;
        if (!name || name.length > 48 || collections.some(item => item.name.toLowerCase() === name.toLowerCase())) return false;
        this.update({collections: [...collections, {name, ids: [id]}]});
        return true;
    }

    assign(name: string, id: string): void {
        this.update({collections: this.state().collections.map(item =>
            item.name === name ? {...item, ids: toggle(item.ids, id)} : item)});
    }

    remove(name: string): void {
        this.update({collections: this.state().collections.filter(item => item.name !== name)});
        if (this.filter() === 'collection:' + name) this.filter.set(null);
    }
}

export function assetLabel(name: string): string {
    // Retain a short discriminator for generated names. Exact paths remain searchable and copyable.
    return name.replace(/[-_]?([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}/i,
        (_match, prefix: string) => ' · ' + prefix.slice(0, 4)).replace(/_/g, ' ').trim();
}

export function assetFolders(paths: readonly string[]): readonly string[] {
    const folders = new Set<string>();
    for (const path of paths) {
        let end = path.indexOf('/');
        while (end >= 0) {
            folders.add(path.slice(0, end));
            end = path.indexOf('/', end + 1);
        }
    }
    return [...folders].sort((a, b) => a.localeCompare(b));
}
