import {computed, inject, Injectable, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {isConfigObject} from '../../../../shared/models/config.model';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {hierarchyTypes} from './scene-entities.model';

export const folderColors = {
    Default: 'var(--color-text-secondary)',
    Amber: '#e7ba70',
    Coral: '#ec9388',
    Green: '#91c990',
    Mint: '#72d5c3',
    Blue: '#8abce9',
    Violet: '#c0a3e7',
};
type FolderColor = keyof typeof folderColors;
interface Tint {scene: string; folder: string; color: FolderColor}
export interface HierarchyFilter {name: string; query: string; type: string}
interface SelectionGroup {scene: string; name: string; keys: string[]}
interface Preferences {filters: HierarchyFilter[]; colors: Tint[]; groups: SelectionGroup[]}

function decode(value: unknown): Preferences {
    const result: Preferences = {filters: [], colors: [], groups: []};
    if (!isConfigObject(value)) return result;
    for (const item of Array.isArray(value['groups']) ? value['groups'] : []) {
        if (!isConfigObject(item)) continue;
        const {scene, name, keys} = item;
        if (typeof scene !== 'string' || typeof name !== 'string' || !name.trim() || !Array.isArray(keys) ||
            result.groups.some(group => group.scene === scene && group.name === name)) continue;
        const valid = keys.filter((key): key is string => typeof key === 'string' && !!key);
        if (valid.length) result.groups.push({scene, name, keys: [...new Set(valid)]});
    }
    for (const item of Array.isArray(value['colors']) ? value['colors'] : []) {
        if (!isConfigObject(item)) continue;
        const {scene, folder, color} = item;
        if (typeof scene === 'string' && typeof folder === 'string' &&
            typeof color === 'string' && Object.hasOwn(folderColors, color)) {
            result.colors.push({scene, folder, color: color as FolderColor});
        }
    }
    for (const item of Array.isArray(value['filters']) ? value['filters'] : []) {
        if (!isConfigObject(item)) continue;
        const {name, query, type} = item;
        if (typeof name === 'string' && name.trim() && typeof query === 'string' && typeof type === 'string' &&
            (!type || Object.hasOwn(hierarchyTypes, type)) && (query.trim() || type) &&
            !result.filters.some(saved => saved.name === name)) {
            result.filters.push({name, query, type});
        }
    }
    return result;
}

/** Personal organization stays in the project layout. Folder IDs are only unique within a scene. */
@Injectable()
export class HierarchyPreferences {
    private readonly editor = inject(EditorService, {optional: true});
    private readonly scene = computed(() => this.editor?.snapshot()?.active_scene_id ?? '');
    private readonly config = signal<Partial<Preferences>>({});
    readonly groups = computed(() => (this.config().groups ?? []).filter(group => group.scene === this.scene()));
    readonly selectionLimit = computed(() => this.editor?.capabilities?.()?.max_selection ?? 4096);
    readonly filters = computed(() => this.config().filters ?? []);
    readonly colors = computed(() => new Map((this.config().colors ?? [])
        .filter(entry => entry.scene === this.scene()).map(entry => [entry.folder, entry.color])));

    constructor() {
        inject(EditorComponentService).connectConfig<Preferences>(
            () => 'editor.hierarchy-tools', this.config, {filters: [], colors: [], groups: []}, decode,
        );
    }

    saveGroup(label: string, selection: readonly string[]): void {
        const name = label.trim();
        if (!name || !selection.length || selection.length > this.selectionLimit()) return;
        const scene = this.scene();
        this.config.update(config => ({
            ...config,
            groups: [
                ...(config.groups ?? []).filter(group => group.scene !== scene || group.name !== name),
                {scene, name, keys: [...new Set(selection)]},
            ],
        }));
    }

    removeGroup(name: string): void {
        this.config.update(config => ({
            ...config,
            groups: (config.groups ?? []).filter(group => group.scene !== this.scene() || group.name !== name),
        }));
    }

    setColor(folder: string, color: FolderColor): void {
        const scene = this.scene();
        this.config.update(config => {
            const colors = (config.colors ?? []).filter(entry => entry.scene !== scene || entry.folder !== folder);
            if (color !== 'Default') colors.push({scene, folder, color});
            return {...config, colors};
        });
    }

    save(filter: HierarchyFilter): void {
        const name = filter.name.trim();
        if (!name || (!filter.query.trim() && !filter.type)) return;
        this.config.update(config => ({
            ...config, filters: [...this.filters().filter(item => item.name !== name), {...filter, name}],
        }));
    }

    remove(name: string): void {
        this.config.update(config => ({...config, filters: this.filters().filter(item => item.name !== name)}));
    }
}
