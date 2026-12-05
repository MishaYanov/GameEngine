import type {SceneEntity, SceneOrganization} from '../../../../core/editor/editor.models';

export type HierarchyEntity = Pick<SceneEntity,
    'key' | 'name' | 'parent' | 'model_path' | 'linked_prefab' | 'player_controller' | 'camera'> &
    Partial<Pick<SceneEntity, 'renderable' | 'light' | 'sky' | 'particle_emitter' | 'collider'>>;

export const hierarchyTypes = {
    mesh: 'Meshes', camera: 'Cameras', light: 'Lights', player: 'Players', particle: 'Particles',
    sky: 'Skies', collider: 'Colliders', linked: 'Linked props',
    hidden: 'Hidden meshes', locked: 'Pick locked',
};

export function matchesHierarchyType(entity: HierarchyEntity, type: string): boolean {
    switch (type) {
        case 'mesh': return !!entity.renderable;
        case 'camera': return !!entity.camera;
        case 'light': return !!entity.light;
        case 'player': return !!entity.player_controller;
        case 'particle': return !!entity.particle_emitter;
        case 'sky': return !!entity.sky;
        case 'collider': return !!entity.collider;
        case 'linked': return !!entity.linked_prefab;
        default: return false;
    }
}

export function hierarchyIcon(entity: HierarchyEntity) {
    if (entity.camera) return 'camera';
    if (entity.player_controller) return 'player';
    if (entity.light) return 'light';
    if (entity.sky) return 'sky';
    if (entity.particle_emitter) return 'particle';
    if (entity.linked_prefab) return 'layers';
    if (entity.renderable) return 'cube';
    return entity.collider ? 'collider' : 'object';
}

export interface SceneEntitiesModel {
    readonly projectOpen: boolean;
    readonly entities: readonly HierarchyEntity[];
    readonly organization?: SceneOrganization;
}

export function sameHierarchyScene(previous: SceneEntitiesModel, next: SceneEntitiesModel): boolean {
    return previous.projectOpen === next.projectOpen && previous.organization === next.organization &&
        (previous.entities === next.entities || previous.entities.length === next.entities.length &&
            previous.entities.every((entity, index) => {
                const candidate = next.entities[index];
                return entity === candidate || entity.key === candidate.key && entity.name === candidate.name &&
                    entity.model_path === candidate.model_path && (entity.parent ?? null) === (candidate.parent ?? null) &&
                    Boolean(entity.linked_prefab) === Boolean(candidate.linked_prefab) &&
                    Boolean(entity.player_controller) === Boolean(candidate.player_controller) &&
                    Boolean(entity.camera) === Boolean(candidate.camera) &&
                    Boolean(entity.renderable) === Boolean(candidate.renderable) &&
                    Boolean(entity.light) === Boolean(candidate.light) &&
                    Boolean(entity.sky) === Boolean(candidate.sky) &&
                    Boolean(entity.particle_emitter) === Boolean(candidate.particle_emitter) &&
                    Boolean(entity.collider) === Boolean(candidate.collider);
            }));
}
