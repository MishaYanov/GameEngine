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
interface Preferences {filters: HierarchyFilter[]; colors: Tint[]}

function decode(value: unknown): Preferences {
    const result: Preferences = {filters: [], colors: []};
    if (!isConfigObject(value)) return result;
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
    readonly filters = computed(() => this.config().filters ?? []);
    readonly colors = computed(() => new Map((this.config().colors ?? [])
        .filter(entry => entry.scene === this.scene()).map(entry => [entry.folder, entry.color])));

    constructor() {
        inject(EditorComponentService).connectConfig<Preferences>(
            () => 'editor.hierarchy-tools', this.config, {filters: [], colors: []}, decode,
        );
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
