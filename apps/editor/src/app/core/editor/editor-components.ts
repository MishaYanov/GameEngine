import {type AudioSourceSettings, validAudioSourceSettings} from './audio-source.models';
import {type SkySettings, validSkySettings} from './sky.models';
import {
    type ParticleBurstSettings,
    type ParticleEmitterSettings,
    validParticleBurstSettings,
    validParticleEmitterSettings
} from './particle-emitter.models';
import type {CameraComponentSettings, CameraProjection, Collider, ColliderInteraction, Light, MaterialOverride, Vec3} from './editor.models';
import {type MachineDefinition, validMachine} from './state-machine.models';
import {type CharacterControllerSettings, validControllerSettings,} from './character-controller.models';
import {type AnimationSettings, validAnimationSettings} from './animation.models';
import {type AnimatorSettings, validAnimatorSettings} from './animator.models';
import {type PlayerControllerSettings, validPlayerControllerSettings} from './player-controller.models';

import {validGameActionId} from '../game-input/game-input.models';
import {validLightCone} from './lighting.models';
import {validCatalogAssetId} from './asset-identity.models';
import {validMaterialBinding} from './material-assets.models';

export {validCatalogAssetId} from './asset-identity.models';

export const MAX_COLLIDER_PARTS = 16;

export interface InteractableSettings {
    readonly action: string;
    readonly reach: number;
}

export const MAX_INTERACTION_REACH = 3;

export function validInteractionReach(value: unknown): value is number {
    return typeof value === 'number' && Math.fround(value) > 0 && Math.fround(value) <= MAX_INTERACTION_REACH;
}

export type NativeBehaviorSpec =
	| { readonly kind: 'state_machine'; readonly definition: MachineDefinition }
	| {
			readonly kind: 'key_door';
			readonly actor: string;
			readonly key_trigger: string;
			readonly door: string;
			readonly key_visual: string | null;
	  }
	| {
			readonly kind: 'collectible';
			readonly actor: string;
			readonly trigger: string;
			readonly visual: string | null;
			readonly despawn_owner: boolean;
	  }
	| {
			readonly kind: 'timed_spawner';
			readonly prefab_path: string;
			readonly interval_ticks: number;
			readonly max_alive: number;
			readonly lifetime_ticks: number;
			readonly spawn_offset: Vec3;
			readonly bindings: Readonly<Record<string, string>>;
}
    | { readonly kind: 'projectile'; readonly settings: ProjectileSettings }
    | { readonly kind: 'projectile_launcher'; readonly settings: ProjectileLauncherSettings };

export interface ProjectileSettings {
    readonly speed: number;
    readonly lifetime_ticks: number;
    readonly collision_mask: number;
    readonly impact?: ParticleBurstSettings;
}

export interface ProjectileLauncherSettings {
    readonly prefab_path: string;
    readonly action: string;
    readonly max_alive: number;
    readonly spawn_offset: Vec3;
}

export type LightSettings = Pick<Light, 'kind' | 'color' | 'intensity' | 'range' | 'spot'>;

export interface TerrainTileSettings {
    readonly asset_id: string;
    readonly max_walkable_slope_degrees: number;
    readonly interaction?: ColliderInteraction & {readonly sensor: false};
}

export interface TerrainTileAttachment {
    readonly id: string;
    readonly enabled: boolean;
    readonly settings: TerrainTileSettings;
}

export interface WaterSurfaceSettings {
    readonly asset_id: string;
}

export interface WaterSurfaceAttachment {
    readonly id: string;
    readonly enabled: boolean;
    readonly settings: WaterSurfaceSettings;
}

export type ComponentData =
    | { readonly kind: 'light'; readonly settings: LightSettings }
    | { readonly kind: 'audio_source'; readonly settings: AudioSourceSettings }
    | { readonly kind: 'terrain_tile'; readonly settings: TerrainTileSettings }
    | { readonly kind: 'water_surface'; readonly settings: WaterSurfaceSettings }
	| {
			readonly kind: 'mesh_renderer';
			readonly model_path: string;
			readonly asset_id?: string | null;
			readonly mesh_index?: number | null;
			readonly mesh_id?: string | null;
			readonly material?: MaterialOverride | null;
	  }
	| { readonly kind: 'collider'; readonly collider: Collider }
	| { readonly kind: 'character_controller'; readonly settings: CharacterControllerSettings }
	| { readonly kind: 'player_controller'; readonly settings: PlayerControllerSettings }
	| { readonly kind: 'animation'; readonly settings: AnimationSettings }
	| { readonly kind: 'animator'; readonly settings: AnimatorSettings }
	| { readonly kind: 'camera'; readonly settings: CameraComponentSettings }
	| { readonly kind: 'sky'; readonly settings: SkySettings }
    | { readonly kind: 'particle_emitter'; readonly settings: ParticleEmitterSettings }
    | { readonly kind: 'interactable'; readonly settings: InteractableSettings }
	| { readonly kind: 'script'; readonly settings: ScriptSettings }
	| { readonly kind: 'native_behavior'; readonly behavior: NativeBehaviorSpec };

export type ScriptReference = { readonly entity: string } | { readonly slot: string } | {
    readonly scene_binding: string
};
export type ScriptProperty = boolean | number | string;

export interface ScriptSettings {
    readonly script_id: string;
    readonly config_version: number;
    readonly properties?: Readonly<Record<string, ScriptProperty>>;
    readonly references?: Readonly<Record<string, ScriptReference>>;
}

export function validScriptSettings(value: unknown): value is ScriptSettings {
    if (!record(value) || Object.keys(value).some(key =>
        !['script_id', 'config_version', 'properties', 'references'].includes(key))) return false;
    const id = value['script_id'];
    const field = (name: string) => /^[A-Za-z0-9_-]{1,64}$/.test(name);
    if (typeof id !== 'string' || id.length > 128 || !id.split('.').every(field) ||
        !integer(value['config_version'], 1, 4_294_967_295)) return false;
    const properties = value['properties'];
    if (properties !== undefined && (!record(properties) || Object.keys(properties).length > 32 ||
        !Object.entries(properties).every(([name, property]) => field(name) &&
            (typeof property === 'boolean' ||
                (typeof property === 'number' && Number.isFinite(Math.fround(property))) ||
                (typeof property === 'string' && new TextEncoder().encode(property).length <= 256))))) return false;
    const references = value['references'];
    return references === undefined || (record(references) && Object.keys(references).length <= 32 &&
        Object.entries(references).every(([name, reference]) => field(name) && record(reference) &&
            Object.keys(reference).length === 1 &&
            (nonempty(reference['entity']) ||
                (typeof reference['slot'] === 'string' && field(reference['slot'])) ||
                (typeof reference['scene_binding'] === 'string' && field(reference['scene_binding'])))));
}

export interface ComponentRecord {
	readonly id: string;
	readonly schema_version: 1;
	readonly enabled: boolean;
	readonly data: ComponentData;
}

export interface ComponentTypeDescriptor {
	readonly type_id: string;
	readonly kind: ComponentData['kind'];
	readonly label: string;
	readonly description: string;
	readonly max_per_object: number;
}

export function isSurfaceComponent(kind: ComponentData['kind']): boolean {
    return kind === 'terrain_tile' || kind === 'water_surface';
}

export interface NativeBehaviorAttachment {
	readonly id: string;
	readonly enabled: boolean;
	readonly behavior: NativeBehaviorSpec;
}

function record(value: unknown): value is Record<string, unknown> {
	return typeof value === 'object' && value !== null && !Array.isArray(value);
}
function nonempty(value: unknown): value is string {
	return typeof value === 'string' && value.trim().length > 0;
}
function integer(value: unknown, min: number, max: number): value is number {
	return typeof value === 'number' && Number.isSafeInteger(value) && value >= min && value <= max;
}
function vector(value: unknown, size: number, min: number, max: number): boolean {
	return (
		Array.isArray(value) &&
		value.length === size &&
		value.every(
			(item) =>
				typeof item === 'number' &&
				Number.isFinite(Math.fround(item)) &&
				item >= min &&
				item <= max,
		)
	);
}
function nullableText(value: unknown): boolean {
	return value === null || nonempty(value);
}

export function validFirstPersonCamera(settings: unknown): boolean {
    if (!record(settings) || !nonempty(settings['target']) || !vector(settings['eye_offset'], 3, -100, 100)) return false;
    const between = (key: string, min: number, max: number) => {
        const n = settings[key];
        return typeof n === 'number' && Number.isFinite(n) &&
            Math.fround(n) >= Math.fround(min) && Math.fround(n) <= Math.fround(max);
    };
    const limit = 89 * Math.PI / 180;
    const low = settings['min_pitch'], high = settings['max_pitch'], pitch = settings['initial_pitch'];
    return typeof low === 'number' && typeof high === 'number' && typeof pitch === 'number' &&
        between('min_pitch', -limit, limit) && between('max_pitch', -limit, limit) &&
        low < high && pitch >= low && pitch <= high && between('initial_yaw', -Math.PI, Math.PI) &&
        between('step_smoothing_seconds', 0, 1) && between('bob_height', 0, 0.15) &&
        between('bob_sway', 0, 0.15) && between('stride_length', 0.1, 4);
}

export function validCameraProjection(value: unknown): value is CameraProjection | undefined {
    if (value === undefined) return true;
    if (!record(value)) return false;
    const fields = Object.keys(value).length;
    if (value['mode'] === 'perspective') return fields === 1;
    const height = value['vertical_height'];
    const span = typeof height === 'number' ? Math.fround(height) : NaN;
    // Matches engine-core CameraProjection::MIN_ORTHOGRAPHIC_HEIGHT.
    return value['mode'] === 'orthographic' && fields === 2 && span >= 2 ** -23 && Number.isFinite(span);
}

export function validCameraComponentSettings(value: unknown): value is CameraComponentSettings {
	if (!record(value) || !record(value['lens']) || !record(value['rig'])) return false;
	const {lens, rig} = value;
	if (typeof lens['vertical_fov'] !== 'number' || !(lens['vertical_fov'] > 0 && lens['vertical_fov'] < Math.PI) ||
		typeof lens['near'] !== 'number' || typeof lens['far'] !== 'number' ||
		!Number.isFinite(Math.fround(lens['near'])) || !Number.isFinite(Math.fround(lens['far'])) ||
		!(lens['near'] > 0 && lens['far'] > lens['near']) || !validCameraProjection(lens['projection']) ||
		(lens['projection']?.mode === 'orthographic' && rig['mode'] !== 'fixed' && rig['mode'] !== 'follow')) return false;
	if (rig['mode'] === 'fixed') return rig['settings'] === undefined;
	const settings = rig['settings'];
	if (rig['mode'] === 'first_person') return validFirstPersonCamera(settings);
	if (!record(settings) || !nonempty(settings['target'])) return false;
	if (rig['mode'] === 'follow') return vector(settings['offset'], 3, -Infinity, Infinity) &&
		vector(settings['look_offset'], 3, -Infinity, Infinity) &&
		typeof settings['smoothing_seconds'] === 'number' &&
		settings['smoothing_seconds'] >= 0 && settings['smoothing_seconds'] <= 10;
	return rig['mode'] === 'orbit' &&
		vector(settings['pivot_offset'], 3, -Infinity, Infinity) &&
		['initial_yaw', 'initial_pitch', 'initial_distance', 'min_distance', 'max_distance', 'min_pitch', 'max_pitch',
			'follow_seconds', 'recovery_seconds', 'teleport_distance', 'probe_radius'].every(
			key => typeof settings[key] === 'number' && Number.isFinite(Math.fround(settings[key])),
		) && integer(settings['obstruction_mask'], 1, 0xffff_ffff);
}
export function validCollider(value: unknown): value is Collider {
	if (!record(value) || !vector(value['offset'], 3, -Infinity, Infinity)) return false;
	const interaction = value['interaction'];
	if (
		interaction !== undefined &&
		(!record(interaction) ||
			(interaction['sensor'] !== undefined && typeof interaction['sensor'] !== 'boolean') ||
			(interaction['layers'] !== undefined && !integer(interaction['layers'], 0, 0xffffffff)) ||
			(interaction['mask'] !== undefined && !integer(interaction['mask'], 0, 0xffffffff)))
	)
		return false;
    if (value['kind'] === 'compound') {
        const parts = value['parts'];
        return Object.keys(value).every(key => ['kind', 'offset', 'interaction', 'parts'].includes(key)) &&
            Array.isArray(parts) && parts.length >= 1 && parts.length <= MAX_COLLIDER_PARTS &&
            parts.every(validColliderPart);
    }
    if (value['kind'] === 'oriented_box') {
        return Object.keys(value).every(key => ['kind', 'offset', 'interaction', 'half_extents'].includes(key)) &&
            validHalfExtents(value['half_extents']);
    }
    if (value['kind'] === 'convex_hull') {
        return Object.keys(value).every(key => ['kind', 'offset', 'interaction', 'vertices'].includes(key)) &&
            validColliderVertices(value['vertices'], 4, 128);
    }
    if (value['kind'] === 'static_tri_mesh') {
        const vertices = value['vertices'], indices = value['indices'];
        return Object.keys(value).every(key => ['kind', 'offset', 'interaction', 'vertices', 'indices'].includes(key)) &&
            (!record(interaction) || interaction['sensor'] !== true) && validColliderVertices(vertices, 3, 4096) &&
            Array.isArray(indices) && indices.length >= 3 && indices.length <= 12288 && indices.length % 3 === 0 &&
            indices.every(index => integer(index, 0, vertices.length - 1));
    }
    if (value['kind'] === 'heightfield') {
        const columns = value['columns'], rows = value['rows'], heights = value['heights'], diagonals = value['diagonals'];
        return typeof columns === 'number' && typeof rows === 'number' && integer(columns, 2, 1025) && integer(rows, 2, 1025) &&
            vector(value['cell_size'], 2, Number.MIN_VALUE, Infinity) && Array.isArray(heights) && heights.length === columns * rows &&
            heights.every(h => typeof h === 'number' && Number.isFinite(Math.fround(h))) &&
            (diagonals === undefined || (Array.isArray(diagonals) && (diagonals.length === 0 || diagonals.length === (columns - 1) * (rows - 1)) && diagonals.every(d => d === 0 || d === 1))) &&
            typeof value['max_walkable_slope_degrees'] === 'number' && value['max_walkable_slope_degrees'] >= 0 && value['max_walkable_slope_degrees'] <= 89;
    }
    if (value['kind'] === 'particle_surface') {
        const verts = value['vertices'], indices = value['indices'];
        return Array.isArray(verts) && verts.length >= 3 && verts.every(v => vector(v, 3, -Infinity, Infinity)) &&
            Array.isArray(indices) && indices.length > 0 && indices.length % 3 === 0 && indices.every(index => integer(index, 0, verts.length - 1));
    }
	return value['kind'] === 'box'
		? validHalfExtents(value['half_extents'])
		: value['kind'] === 'sphere' && validRadius(value['radius']);
}

function validColliderVertices(value: unknown, minimum: number, maximum: number): value is readonly (readonly number[])[] {
    return Array.isArray(value) && value.length >= minimum && value.length <= maximum &&
        value.every(point => vector(point, 3, -Infinity, Infinity));
}

function validColliderPart(value: unknown): boolean {
    if (!record(value) || !vector(value['offset'], 3, -Infinity, Infinity)) return false;
    if (value['kind'] === 'oriented_box') {
        return Object.keys(value).every(key => ['kind', 'half_extents', 'offset', 'rotation'].includes(key)) &&
            validHalfExtents(value['half_extents']) && vector(value['rotation'], 3, -Infinity, Infinity);
    }
    return value['kind'] === 'sphere' && Object.keys(value).every(key => ['kind', 'radius', 'offset'].includes(key)) &&
        validRadius(value['radius']);
}

function validHalfExtents(value: unknown): boolean {
    return Array.isArray(value) && value.length === 3 && value.every(validRadius);
}

function validRadius(value: unknown): boolean {
    return typeof value === 'number' && Math.fround(value) > 0 && Number.isFinite(Math.fround(value));
}

export function validLightSettings(value: unknown): value is LightSettings {
    if (!record(value) || Object.keys(value).some(key => !['kind', 'color', 'intensity', 'range', 'spot'].includes(key))) return false;
    return validLightCone(value['kind'], value['spot']) &&
        vector(value['color'], 3, 0, 1) &&
        typeof value['intensity'] === 'number' && value['intensity'] >= 0 && value['intensity'] <= 1_000_000 &&
        typeof value['range'] === 'number' && Number.isFinite(Math.fround(value['range'])) &&
        Math.fround(value['range']) > 0;
}

function validTerrainTileSettings(value: unknown): value is TerrainTileSettings {
    if (!record(value) || Object.keys(value).some(key =>
        !['asset_id', 'max_walkable_slope_degrees', 'interaction'].includes(key))) return false;
    const id = value['asset_id'], slope = value['max_walkable_slope_degrees'], interaction = value['interaction'];
    return validCatalogAssetId(id) && typeof slope === 'number' && slope >= 0 && slope <= 89 &&
        (interaction === undefined || (record(interaction) && Object.keys(interaction).length === 3 &&
            interaction['sensor'] === false && integer(interaction['layers'], 0, 0xffff_ffff) &&
            integer(interaction['mask'], 0, 0xffff_ffff)));
}

export function validMaterialOverride(value: unknown): value is MaterialOverride {
    return record(value) && vector(value['base_color_factor'], 4, 0, 1) &&
        (value['binding'] === undefined || validMaterialBinding(value['binding'])) &&
        (value['saturation'] === undefined || unit(value['saturation'])) &&
        (value['pbr'] == null || validPbrMaterial(value['pbr']));
}

function unit(value: unknown): value is number {
    return typeof value === 'number' && value >= 0 && value <= 1;
}

function validPbrMaterial(value: unknown): boolean {
    if (!record(value) || Object.keys(value).some(key => !['metallic', 'roughness', 'weathering'].includes(key))) return false;
    const layer = value['weathering'];
    return (value['metallic'] == null || unit(value['metallic'])) &&
        (value['roughness'] == null || unit(value['roughness'])) &&
        (layer == null || (record(layer) && Object.keys(layer).length === 5 &&
            validCatalogAssetId(layer['mask_asset_id']) && vector(layer['base_color_linear'], 3, 0, 1) &&
            unit(layer['metallic']) && unit(layer['roughness']) && unit(layer['strength'])));
}

function validWaterSurfaceSettings(value: unknown): value is WaterSurfaceSettings {
    return record(value) && Object.keys(value).length === 1 && validCatalogAssetId(value['asset_id']);
}

export function validTerrainTileAttachment(value: unknown): value is TerrainTileAttachment {
    return record(value) && Object.keys(value).length === 3 && typeof value['id'] === 'string' &&
        /^[A-Za-z0-9_-]{1,128}$/.test(value['id']) && typeof value['enabled'] === 'boolean' &&
        validTerrainTileSettings(value['settings']);
}

export function validWaterSurfaceAttachment(value: unknown): value is WaterSurfaceAttachment {
    return record(value) && Object.keys(value).length === 3 && typeof value['id'] === 'string' &&
        /^[A-Za-z0-9_-]{1,128}$/.test(value['id']) && typeof value['enabled'] === 'boolean' &&
        validWaterSurfaceSettings(value['settings']);
}

export function validComponentRecord(value: unknown): value is ComponentRecord {
	if (
		!record(value) ||
		typeof value['id'] !== 'string' ||
		!/^[A-Za-z0-9_-]{1,128}$/.test(value['id']) ||
		value['schema_version'] !== 1 ||
		typeof value['enabled'] !== 'boolean' ||
		!record(value['data'])
	)
		return false;
	const data = value['data'];
	if (data['kind'] === 'terrain_tile') return Object.keys(data).length === 2 && validTerrainTileSettings(data['settings']);
	if (data['kind'] === 'water_surface') return Object.keys(data).length === 2 && validWaterSurfaceSettings(data['settings']);
	if (data['kind'] === 'mesh_renderer') {
		const material = data['material'];
		const meshId = data['mesh_id'];
		return (
			nonempty(data['model_path']) &&
			(data['asset_id'] == null || nonempty(data['asset_id'])) &&
			(data['mesh_index'] == null || integer(data['mesh_index'], 0, 1_000_000)) &&
			(meshId == null || (nonempty(data['asset_id']) && typeof meshId === 'string' &&
				/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(meshId) &&
				meshId !== '00000000-0000-0000-0000-000000000000')) &&
			(material == null || validMaterialOverride(material))
		);
	}
	if (data['kind'] === 'audio_source') return validAudioSourceSettings(data['settings']);
    if (data['kind'] === 'light') return Object.keys(data).length === 2 && validLightSettings(data['settings']);
	if (data['kind'] === 'sky') return validSkySettings(data['settings']);
    if (data['kind'] === 'particle_emitter') return Object.keys(data).length === 2 && validParticleEmitterSettings(data['settings']);
	if (data['kind'] === 'script') return validScriptSettings(data['settings']);
	if (data['kind'] === 'collider') return validCollider(data['collider']);
	if (data['kind'] === 'character_controller') return validControllerSettings(data['settings']);
	if (data['kind'] === 'player_controller') return validPlayerControllerSettings(data['settings']) &&
		(value['enabled'] || !data['settings'].local);
	if (data['kind'] === 'animation') return validAnimationSettings(data['settings']);
	if (data['kind'] === 'animator') return validAnimatorSettings(data['settings']);
	if (data['kind'] === 'camera') return validCameraComponentSettings(data['settings']);
    if (data['kind'] === 'interactable') {
        const settings = data['settings'];
        return Object.keys(data).length === 2 && record(settings) && Object.keys(settings).length === 2 &&
            validGameActionId(settings['action']) && validInteractionReach(settings['reach']);
    }
	if (data['kind'] !== 'native_behavior' || !record(data['behavior'])) return false;
	const behavior = data['behavior'];
	switch (behavior['kind']) {
		case 'state_machine':
			return validMachine(behavior['definition']);
		case 'key_door':
			return (
				nonempty(behavior['actor']) &&
				nonempty(behavior['key_trigger']) &&
				nonempty(behavior['door']) &&
				nullableText(behavior['key_visual']) &&
				new Set([behavior['actor'], behavior['key_trigger'], behavior['door']]).size === 3
			);
		case 'collectible':
			return (
				nonempty(behavior['actor']) &&
				nonempty(behavior['trigger']) &&
				behavior['actor'] !== behavior['trigger'] &&
				nullableText(behavior['visual']) &&
				typeof behavior['despawn_owner'] === 'boolean'
			);
		case 'timed_spawner':
			return (
				nonempty(behavior['prefab_path']) &&
				integer(behavior['interval_ticks'], 1, 1_000_000) &&
				integer(behavior['max_alive'], 1, 128) &&
				integer(behavior['lifetime_ticks'], 1, 1_000_000) &&
				vector(behavior['spawn_offset'], 3, -1_000_000, 1_000_000) &&
				record(behavior['bindings']) &&
				Object.keys(behavior['bindings']).length <= 32 &&
				Object.entries(behavior['bindings']).every(
					([name, target]) => /^[A-Za-z0-9_-]{1,64}$/.test(name) && nonempty(target),
				)
			);
        case 'projectile': {
            const settings = behavior['settings'];
            return record(settings) && typeof settings['speed'] === 'number' &&
                Math.fround(settings['speed']) >= Math.fround(0.01) && Math.fround(settings['speed']) <= 1000 &&
                integer(settings['lifetime_ticks'], 1, 1_000_000) && integer(settings['collision_mask'], 0, 0xffff_ffff) &&
                (settings['impact'] === undefined || validParticleBurstSettings(settings['impact']));
        }
        case 'projectile_launcher': {
            const settings = behavior['settings'];
            return record(settings) && nonempty(settings['prefab_path']) &&
                validGameActionId(settings['action']) && integer(settings['max_alive'], 1, 128) &&
                vector(settings['spawn_offset'], 3, -1000, 1000);
        }
		default:
			return false;
	}
}

export function validComponentViews(value: unknown): value is readonly ComponentRecord[] {
	if (!Array.isArray(value) || value.length > 16 || !value.every(validComponentRecord))
		return false;
	return (
		new Set(value.map((component) => component.id)).size === value.length &&
		(value.length <= 1 || value.every((component) => !isSurfaceComponent(component.data.kind))) &&
		value.filter((component) => component.data.kind === 'mesh_renderer').length <= 1 &&
		value.filter((component) => component.data.kind === 'collider').length <= 1 &&
		value.filter((component) => component.data.kind === 'audio_source').length <= 1 &&
		value.filter((component) => component.data.kind === 'character_controller').length <= 1 &&
		value.filter((component) => component.data.kind === 'player_controller').length <= 1 &&
		value.filter((component) => component.data.kind === 'animation').length <= 1 &&
		value.filter((component) => component.data.kind === 'animator').length <= 1 &&
		value.filter((component) => component.data.kind === 'camera').length <= 1 &&
        value.filter((component) => component.data.kind === 'particle_emitter').length <= 1 &&
        value.filter((component) => component.data.kind === 'light').length <= 1 &&
        value.filter((component) => component.data.kind === 'interactable').length <= 1 &&
		value.filter((component) => component.data.kind === 'script').length <= 8 &&
		value.filter((component) => component.data.kind === 'native_behavior').length <= 8
	);
}

export function validComponentTypes(value: unknown): value is readonly ComponentTypeDescriptor[] {
	if (
		!Array.isArray(value) ||
		!value.every(
			(item: unknown) =>
				record(item) &&
				nonempty(item['type_id']) &&
				[
					'mesh_renderer',
					'collider',
					'audio_source',
					'native_behavior',
					'script',
					'character_controller',
					'player_controller',
					'animation',
					'animator',
					'camera',
					'sky',
                    'light',
                    'particle_emitter',
                    'terrain_tile',
                    'water_surface',
                    'interactable',
				].includes(String(item['kind'])) &&
				(item['kind'] !== 'terrain_tile' || item['type_id'] === 'engine.terrain_tile') &&
				(item['kind'] !== 'water_surface' || item['type_id'] === 'engine.water_surface') &&
				nonempty(item['label']) &&
				nonempty(item['description']) &&
				integer(item['max_per_object'], 1, item['kind'] === 'native_behavior' || item['kind'] === 'script' ? 8 : 1),
		)
	)
		return false;
	return (
		new Set(value.map((item) => item.type_id)).size === value.length &&
		new Set(value.map((item) => item.kind)).size === value.length
	);
}
