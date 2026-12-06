import type {SceneEntity, SceneOrganization} from '../../../../core/editor/editor.models';

export type HierarchyEntity = Pick<SceneEntity,
    'key' | 'name' | 'parent' | 'model_path' | 'linked_prefab' | 'player_controller' | 'camera'> &
    Partial<Pick<SceneEntity, 'renderable' | 'asset_id' | 'mesh_id' | 'material' | 'component_views' | 'collision_enabled' | 'light' | 'sky' | 'particle_emitter' | 'collider' | 'terrain_tile' | 'water_surface'>>;

export const hierarchyTypes = {
    mesh: 'Meshes', camera: 'Cameras', light: 'Lights', player: 'Players', particle: 'Particles',
    sky: 'Skies', terrain: 'Terrain', water: 'Water', collider: 'Colliders', linked: 'Linked props',
    missingCollider: 'Meshes without colliders', collisionOff: 'Collision disabled',
    material: 'Material overrides', graph: 'Material graphs', pbr: 'PBR overrides',
    hidden: 'Hidden meshes', locked: 'Pick locked',
};

export function matchesHierarchyType(entity: HierarchyEntity, type: string): boolean {
    switch (type) {
        case 'missingCollider': return !!entity.renderable && !entity.collider;
        case 'collisionOff': return entity.collision_enabled === false;
        case 'material': return !!entity.material;
        case 'graph': return !!entity.material?.source_graph;
        case 'pbr': return !!entity.material?.pbr;
        case 'mesh': return !!entity.renderable;
        case 'camera': return !!entity.camera;
        case 'light': return !!entity.light;
        case 'player': return !!entity.player_controller;
        case 'particle': return !!entity.particle_emitter;
        case 'sky': return !!entity.sky;
        case 'terrain': return !!entity.terrain_tile;
        case 'water': return !!entity.water_surface;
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
    if (entity.terrain_tile) return 'terrain';
    if (entity.water_surface) return 'water';
    if (entity.linked_prefab) return 'layers';
    if (entity.renderable) return 'cube';
    return entity.collider ? 'collider' : 'object';
}

export interface SceneEntitiesModel {
    readonly projectOpen: boolean;
    readonly entities: readonly HierarchyEntity[];
    readonly organization?: SceneOrganization;
}

function sameFilterFields(a: HierarchyEntity, b: HierarchyEntity): boolean {
    const left = a.component_views;
    const right = b.component_views;
    return a.asset_id === b.asset_id && a.mesh_id === b.mesh_id && a.collision_enabled === b.collision_enabled &&
        (a.material === b.material || Boolean(a.material) === Boolean(b.material) &&
            Boolean(a.material?.source_graph) === Boolean(b.material?.source_graph) &&
            Boolean(a.material?.pbr) === Boolean(b.material?.pbr) &&
            a.material?.pbr?.weathering?.mask_asset_id === b.material?.pbr?.weathering?.mask_asset_id) &&
        (left === right || left?.length === right?.length &&
            !!left?.every((record, index) => record.data.kind === right?.[index]?.data.kind));
}

export function sameHierarchyScene(previous: SceneEntitiesModel, next: SceneEntitiesModel): boolean {
    return previous.projectOpen === next.projectOpen && previous.organization === next.organization &&
        (previous.entities === next.entities || previous.entities.length === next.entities.length &&
            previous.entities.every((entity, index) => {
                const candidate = next.entities[index];
                return entity === candidate || entity.key === candidate.key && entity.name === candidate.name &&
                    entity.model_path === candidate.model_path && (entity.parent ?? null) === (candidate.parent ?? null) &&
                    sameFilterFields(entity, candidate) &&
                    Boolean(entity.linked_prefab) === Boolean(candidate.linked_prefab) &&
                    Boolean(entity.player_controller) === Boolean(candidate.player_controller) &&
                    Boolean(entity.camera) === Boolean(candidate.camera) &&
                    Boolean(entity.renderable) === Boolean(candidate.renderable) &&
                    Boolean(entity.light) === Boolean(candidate.light) &&
                    Boolean(entity.sky) === Boolean(candidate.sky) &&
                    Boolean(entity.particle_emitter) === Boolean(candidate.particle_emitter) &&
                    Boolean(entity.terrain_tile) === Boolean(candidate.terrain_tile) &&
                    Boolean(entity.water_surface) === Boolean(candidate.water_surface) &&
                    Boolean(entity.collider) === Boolean(candidate.collider);
            }));
}
