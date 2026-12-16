import type {EditorSnapshot, EntityKey, MaterialOverride, SceneEntity} from '../../../../core/editor/editor.models';
import type {ComponentData} from '../../../../core/editor/editor-components';

export interface SceneAssetUse {
    readonly entity?: EntityKey;
    readonly owner: string;
    readonly field: string;
    readonly id?: string | null;
    readonly path?: string | null;
}

export function sceneAssetUses(snapshot: EditorSnapshot): readonly SceneAssetUse[] {
    const result: SceneAssetUse[] = [];
    const add = (owner: string, field: string, id?: string | null, path?: string | null, entity?: EntityKey) => {
        if (id || path) result.push({owner, field, id, path, entity});
    };
    for (const entity of snapshot.document.entities) {
        const reference = (field: string, id?: string | null, path?: string | null) =>
            add(entity.name, field, id, path, entity.key);
        if (entity.renderable || entity.asset_id) reference('Model', entity.asset_id, entity.model_path);
        reference('Linked Prop', entity.linked_prefab?.source.source_id, entity.linked_prefab?.source.path);
        if (entity.component_views) {
            for (const component of entity.component_views) componentReferences(component.data, reference);
        } else {
            legacyReferences(entity, reference);
        }
    }
    add(snapshot.project.name, 'HUD', snapshot.project.game_hud);
    add(snapshot.project.name, 'Pause Menu', snapshot.project.game_pause_ui);
    return result;
}

type AddReference = (field: string, id?: string | null, path?: string | null) => void;

function materialReferences(material: MaterialOverride | null | undefined, add: AddReference): void {
    const binding = material?.binding;
    if (!binding) return;
    add('Material', binding.asset_id);
    for (const [name, override] of Object.entries(binding.overrides ?? {})) {
        if (override.type === 'texture') add(`Material texture · ${name}`, override.value);
    }
}

function legacyReferences(entity: SceneEntity, add: AddReference): void {
    materialReferences(entity.material, add);
    add('Terrain Tile', entity.terrain_tile?.settings.asset_id);
    add('Water Recipe', entity.water_surface?.settings.asset_id);
    add('Animation source', entity.animation?.settings.source.asset_id);
    add('Animator', entity.animator?.settings.asset_id);
    const input = entity.player_controller?.settings.input;
    if (input?.kind === 'asset') add('Input Actions', input.asset_id);
    const sky = entity.sky?.settings.background;
    if (sky?.kind === 'panorama') add('Sky panorama', sky.image);
    add('Particle sprite', entity.particle_emitter?.settings.sprite_asset_id);
}

function componentReferences(data: ComponentData, add: AddReference): void {
    switch (data.kind) {
        case 'mesh_renderer': materialReferences(data.material, add); break;
        case 'terrain_tile': add('Terrain Tile', data.settings.asset_id); break;
        case 'water_surface': add('Water Recipe', data.settings.asset_id); break;
        case 'animation': add('Animation source', data.settings.source.asset_id); break;
        case 'animator':
            add('Animator', data.settings.asset_id);
            if (data.settings.binding.kind === 'imported') add('Animation source', data.settings.binding.source.asset_id);
            break;
        case 'audio_source': add('Audio Clip', data.settings.clip?.asset); break;
        case 'player_controller':
            if (data.settings.input.kind === 'asset') add('Input Actions', data.settings.input.asset_id);
            break;
        case 'sky':
            if (data.settings.background?.kind === 'panorama') add('Sky panorama', data.settings.background.image);
            break;
        case 'particle_emitter': add('Particle sprite', data.settings.sprite_asset_id); break;
        case 'script':
            if (data.settings.script_id.startsWith('asset.')) add('Rust Script', data.settings.script_id.slice(6));
            break;
        case 'native_behavior':
            if (data.behavior.kind === 'timed_spawner') add('Spawn Prop', null, data.behavior.prefab_path);
            if (data.behavior.kind === 'projectile_launcher') add('Projectile Prop', null, data.behavior.settings.prefab_path);
            break;
    }
}
