import type {SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {buildHierarchy, type HierarchyKey} from '../scene-entities-panel/hierarchy-tree';
import type {SceneEntitiesModel} from '../scene-entities-panel/scene-entities.model';

export const settings = {
    appearance: 'Editor settings · Theme and interface density',
    layout: 'Workspace layout and panels',
    builder: 'Game Builder · Player profiles, map blueprints and design documents',
    worldBuilder: 'World Builder · Live terrain, roads, villages and asset buckets',
    projectPlan: 'Agent · Project plan and automated gameplay checks',
    physics: 'Physics layers and collision settings',
    lights: 'Scene lighting and environment settings',
    camera: 'Game camera settings',
    history: 'Undo history',
    performance: 'Performance dashboard',
    inspectors: 'Lock Inspector',
    quad: 'Four views',
    level: 'Level design workspace',
    lighting: 'Lighting workspace',
    animation: 'Animation workspace',
};

export function objectResults(scene: SceneEntitiesModel): SearchPickerOption[] {
    const tree = buildHierarchy(scene.entities, scene.organization);
    const paths = new Map<HierarchyKey, string>();
    const path = (key: HierarchyKey) => {
        const chain: HierarchyKey[] = [];
        const seen = new Set<HierarchyKey>();
        let parent = tree.rowParents.get(key);
        while (parent && !seen.has(parent) && !paths.has(parent)) {
            chain.push(parent);
            seen.add(parent);
            parent = tree.rowParents.get(parent);
        }
        let text = parent ? paths.get(parent) ?? '' : '';
        for (const part of chain.reverse()) {
            text = [text, tree.items.get(part)?.name].filter(Boolean).join(' / ');
            paths.set(part, text);
        }
        return text;
    };
    return scene.entities.map(entity => {
        const location = path(`entity:${entity.key}`);
        return {
            id: 'object:' + entity.key,
            label: entity.name || entity.key,
            keywords: ['object', location, entity.model_path].join(' '),
            description: ['Object', location || 'Scene root', entity.key].join(' · '),
        };
    });
}

export function assetResults(entries: readonly {path: string; name: string; kind: string}[]): SearchPickerOption[] {
    return entries.map(entry => ({
        id: 'asset:' + entry.path,
        label: entry.name || entry.path,
        keywords: 'asset ' + entry.kind,
        description: 'Asset · ' + entry.path,
    }));
}
