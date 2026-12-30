import type {
	AudioEventBinding,
	AudioGameplaySignal,
	AudioSourceBus,
	AudioSourcePlayback,
	LegacyCombatCue
} from '../../../../core/editor/audio-source.models';
import {validAudioProjectEventName} from '../../../../core/editor/audio-source.models';
import {
	type ComponentData,
	type ComponentRecord,
	type NativeBehaviorSpec,
	validInteractionReach,
} from '../../../../core/editor/editor-components';
import {validGameActionId} from '../../../../core/game-input/game-input.models';
import type {Collider, ModelAsset, SceneEntity, Vec3, Vec4} from '../../../../core/editor/editor.models';
import {parseF32} from '../../../../core/editor/authoring-number';
import {
	DEFAULT_PARTICLE_EMITTER,
	PARTICLE_NUMBER_FIELDS,
	PARTICLE_SPAWN_RADIUS_ERROR,
	type ParticleEmitterSettings,
    type ParticleCollisionDraft, particleCollisionDraft, particleCollisionSettings,
	type ParticleMotionDraft,
	particleMotionDraft,
	particleMotionSettings,
	type ParticleNumberKey,
	particleSpawnDraft,
	type ParticleSpawnDraft,
	particleSpawnRadius,
	validParticleEmitterSettings,
} from '../../../../core/editor/particle-emitter.models';
import {cameraComponentDraft, type CameraComponentDraft, cameraComponentFromDraft} from './camera-component-draft';
import {skyComponentDraft, type SkyComponentDraft, skyComponentFromDraft} from './sky-component-draft';
import type {InputActionsRef, PlayerMovementSpace} from '../../../../core/editor/player-controller.models';
import {
	defaultMachine,
	type MachineDefinition,
	machineError,
	machineReferences,
} from '../../../../core/editor/state-machine.models';
import {
	type CharacterControllerSettings,
	CONTROLLER_FIELDS,
	type ControllerNumberKey,
} from '../../../../core/editor/character-controller.models';
import {type AnimationSettings, validAnimationSettings,} from '../../../../core/editor/animation.models';

import type {ScriptDescriptor} from '../../../../core/editor/object-scripts.models';
import {scriptDraft, type ScriptDraft, scriptSettings} from './script-component-draft';
import {pbrMaterialDraft, pbrMaterialFromDraft, type PbrMaterialDraft} from './pbr-material-draft';
import {bindingDraft, bindingFromDraft, type BindingDraft} from '../materials/material-draft';
import {isMaterialTarget, type MaterialTarget} from '../materials/material-target';
import {surfaceHeightTargets} from './surface-height-targets';
import type {LightKind} from '../../../../core/editor/lighting.models';
import {spotConeDraft, type SpotConeDraft, spotConeValues} from './spot-cone-draft';

export {acceptsSaturation, isMaterialTarget} from '../materials/material-target';

export interface ComponentTarget extends MaterialTarget, Partial<Pick<SceneEntity,
	'transform' | 'active' | 'light' | 'character_controller' | 'player_controller'>> {
	readonly key: string;
	readonly name: string;
	readonly collider?: Collider | null;
	readonly collision_enabled?: boolean;
	readonly boundRigidBody?: boolean;
    readonly parent?: string | null;
}

/** A disabled attachment can be enabled by the action. Its object must be active. */
export function machineLightTarget(target: ComponentTarget) {
	if (target.active === false) return undefined;
	if (target.light) return target.light.settings;
	const light = (target.component_views ?? target.components)?.find(({data}) => data.kind === 'light');
	return light?.data.kind === 'light' ? light.data.settings : undefined;
}

export interface ComponentDraft {
	id: string;
	kind: ComponentData['kind'];
	enabled: boolean;
	model_path: string;
	script: ScriptDraft;
	mesh_index: string;
	mesh_id: string;
	tint: boolean;
	materialBinding: BindingDraft;
	saturation: string;
	color: { r: string; g: string; b: string; a: string };
	pbr: PbrMaterialDraft;
    behavior_kind: NativeBehaviorSpec['kind'];
	machine: MachineDefinition;
	controller: Record<ControllerNumberKey, string> & {
		jump_action: string;
		max_slope_degrees: string;
		crouch: boolean;
		crouch_action: string;
		crouch_height: string;
		crouch_speed: string;
	};
	playerController: {input: InputActionsRef; space: PlayerMovementSpace; control_graph?: string};
	animation: AnimationSettings | null;
	camera: CameraComponentDraft;
	sky: SkyComponentDraft;
	light: {kind: LightKind; color: Record<'red' | 'green' | 'blue', string>; intensity: string; range: string; spot: SpotConeDraft};
	particle: Record<ParticleNumberKey | 'r' | 'g' | 'b' | 'sprite_asset_id', string> & {
		linger_on_despawn: boolean;
		environment_time: boolean;
		spawn: ParticleSpawnDraft;
		motion: ParticleMotionDraft;
        physics: ParticleCollisionDraft;
		lifetime_curve?: ParticleEmitterSettings['lifetime_curve'];
		sprite_blend?: ParticleEmitterSettings['sprite_blend'];
		sprite_sheet?: ParticleEmitterSettings['sprite_sheet'];
		variation?: ParticleEmitterSettings['variation'];
	};
    audioSource: {
        clipId: string; gain: string; loop: boolean; playback: AudioSourcePlayback; bus: AudioSourceBus;
        spatial: 'two_d' | 'spatial'; near: string; far: string; occlusion: boolean;
        eventKind: AudioEventBinding['kind'] | 'none'; signal: AudioGameplaySignal;
        eventClip: string; eventMarker: string; projectEvent: string; replacesCue: LegacyCombatCue | '';
        gainReductionPercent: string; pitchVariationCents: string;
        stopEvent: string; fadeInMs: string; fadeOutMs: string;
        footstepActor: string; footstepSurface: string; stepCm: string;
    };
    interactable: { action: string; reach: string };
	actor: string;
	key_trigger: string;
	door: string;
	key_visual: string;
	trigger: string;
	visual: string;
	despawn_owner: boolean;
	prefab_path: string;
	interval_ticks: string;
	max_alive: string;
	lifetime_ticks: string;
	spawn_offset: { x: string; y: string; z: string };
	bindings: { name: string; target: string }[];
    projectile: {
        speed: string;
        collisionMask: string;
        impact: boolean;
        impactCount: string;
        impactSprite: string;
        impactLifetime: string;
        impactSize: string;
        launchAction: string;
        launchOffset: { x: string; y: string; z: string };
    };
}

export function componentDraft(
	kind: ComponentData['kind'],
	id: string,
	owner: string,
	value?: ComponentRecord,
): ComponentDraft {
	const draft: ComponentDraft = {
		id,
		kind,
		enabled: value?.enabled ?? true,
		model_path: '',
		script: scriptDraft(),
		mesh_index: '',
		mesh_id: '',
		tint: false,
		materialBinding: bindingDraft(),
		saturation: '',
		color: { r: '1', g: '1', b: '1', a: '1' },
		pbr: pbrMaterialDraft(),
		behavior_kind: 'key_door',
		machine: defaultMachine(),
		controller: {
			...(Object.fromEntries(
				CONTROLLER_FIELDS.map((field) => [field.key, String(field.initial)]),
			) as Record<ControllerNumberKey, string>),
			jump_action: 'jump',
			max_slope_degrees: '',
			crouch: false,
			crouch_action: 'crouch',
			crouch_height: '1',
			crouch_speed: '2',
		},
		playerController: {input: {kind: 'project_default'}, space: 'camera_relative'},
		animation: null,
		camera: cameraComponentDraft(),
		sky: skyComponentDraft(),
		light: {kind: 'point', color: {red: '1', green: '1', blue: '1'}, intensity: '0.75', range: '10', spot: spotConeDraft()},
		particle: particleDraft(value?.data.kind === 'particle_emitter'
			? value.data.settings : {...DEFAULT_PARTICLE_EMITTER, simulation_space: 'world'}),
        audioSource: {clipId: '', gain: '1', loop: false, playback: 'on_scene_enter', bus: 'effects',
            spatial: 'two_d', near: '1', far: '20', occlusion: false, eventKind: 'none', signal: 'activated',
            eventClip: '', eventMarker: '', projectEvent: '', replacesCue: '',
            gainReductionPercent: '0', pitchVariationCents: '0',
            stopEvent: '', fadeInMs: '0', fadeOutMs: '0', footstepActor: '', footstepSurface: '', stepCm: '80'},
        interactable: {action: 'interact', reach: '1'},
		actor: '',
		key_trigger: '',
		door: owner,
		key_visual: '',
		trigger: '',
		visual: '',
		despawn_owner: false,
		prefab_path: '',
		interval_ticks: '60',
		max_alive: '4',
		lifetime_ticks: '300',
		spawn_offset: { x: '2', y: '0', z: '0' },
		bindings: [],
        projectile: {
            speed: '8', collisionMask: String(0xffff_ffff), impact: true, impactCount: '12',
            impactSprite: '', impactLifetime: '0.6', impactSize: '0.14', launchAction: 'launch',
            launchOffset: {x: '0', y: '0', z: '-0.5'}
        },
	};
	if (!value) return draft;
	if (value.data.kind === 'mesh_renderer') {
		draft.model_path = value.data.model_path;
		draft.mesh_index = value.data.mesh_index == null ? '' : String(value.data.mesh_index);
		draft.mesh_id = value.data.mesh_id ?? '';
		const material = value.data.material;
		const color = material?.base_color_factor ?? [1, 1, 1, 1];
		draft.materialBinding = bindingDraft(material?.binding);
		draft.tint = !!material && ((!material.pbr && !material.binding && material.saturation === undefined) ||
			color.some(channel => channel !== 1));
		draft.saturation = material?.saturation === undefined ? '' : String(material.saturation);
		draft.pbr = pbrMaterialDraft(material?.pbr);
		draft.color = {
			r: String(color[0]),
			g: String(color[1]),
			b: String(color[2]),
			a: String(color[3]),
		};
	} else if (value.data.kind === 'character_controller') {
		draft.controller = {
			...(Object.fromEntries(
				CONTROLLER_FIELDS.map((field) => [
					field.key,
					String(
						value.data.kind === 'character_controller'
							? value.data.settings[field.key]
							: field.initial,
					),
				]),
			) as Record<ControllerNumberKey, string>),
			jump_action: value.data.settings.jump_action,
			max_slope_degrees: String(value.data.settings.max_slope_degrees ?? ''),
			crouch: !!value.data.settings.crouch,
			crouch_action: value.data.settings.crouch?.action ?? draft.controller.crouch_action,
			crouch_height: String(value.data.settings.crouch?.height ?? draft.controller.crouch_height),
			crouch_speed: String(value.data.settings.crouch?.speed ?? draft.controller.crouch_speed),
		};
	} else if (value.data.kind === 'animation') {
		draft.animation = structuredClone(value.data.settings);
	} else if (value.data.kind === 'player_controller') {
		const {input, space, control_graph} = value.data.settings;
		draft.playerController = {input, space, ...(control_graph ? {control_graph} : {})};
	} else if (value.data.kind === 'audio_source') {
        const {clip, gain, loop, playback, bus, spatial, occlusion, event, replaces_cue} = value.data.settings;
        const distance = spatial?.mode === 'spatial' ? spatial : undefined;
        draft.audioSource = {clipId: clip?.asset ?? '', gain: String(gain), loop, playback, bus,
            spatial: spatial?.mode ?? 'two_d', near: String(distance?.near ?? 1), far: String(distance?.far ?? 20),
            occlusion: occlusion ?? false,
            eventKind: event?.kind ?? 'none', signal: event?.kind === 'gameplay_signal' ? event.signal : 'activated',
            eventClip: event?.kind === 'animation_marker' ? event.clip : '',
            projectEvent: event?.kind === 'project_event' ? event.name : '',
            stopEvent: value.data.settings.stop_event ?? '',
            fadeInMs: String(value.data.settings.fade_in_ms ?? 0),
            fadeOutMs: String(value.data.settings.fade_out_ms ?? 0),
            footstepActor: event?.kind === 'footstep' ? event.actor : '',
            footstepSurface: event?.kind === 'footstep' ? event.surface ?? '' : '',
            stepCm: event?.kind === 'footstep' ? String(event.step_cm) : '80',
            gainReductionPercent: String(value.data.settings.gain_reduction_percent ?? 0),
            pitchVariationCents: String(value.data.settings.pitch_variation_cents ?? 0),
            eventMarker: event?.kind === 'animation_marker' ? event.marker : '', replacesCue: replaces_cue ?? ''};
	} else if (value.data.kind === 'camera') {
		draft.camera = cameraComponentDraft(value.data.settings);
    } else if (value.data.kind === 'light') {
        const {kind, color: [r, g, b], intensity, range, spot} = value.data.settings;
        draft.light = {kind, color: {red: String(r), green: String(g), blue: String(b)}, intensity: String(intensity),
            range: String(range), spot: spotConeDraft(spot)};
	} else if (value.data.kind === 'sky') {
		draft.sky = skyComponentDraft(value.data.settings);
    } else if (value.data.kind === 'interactable') {
        draft.interactable = {action: value.data.settings.action, reach: String(value.data.settings.reach)};
	} else if (value.data.kind === 'script') {
		draft.script = scriptDraft(value.data.settings);
	} else if (value.data.kind === 'native_behavior') {
		const behavior = value.data.behavior;
		draft.behavior_kind = behavior.kind;
		if (behavior.kind === 'state_machine') {
			draft.machine = structuredClone(behavior.definition);
		} else if (behavior.kind === 'timed_spawner') {
			draft.prefab_path = behavior.prefab_path;
			draft.interval_ticks = String(behavior.interval_ticks);
			draft.max_alive = String(behavior.max_alive);
			draft.lifetime_ticks = String(behavior.lifetime_ticks);
			draft.spawn_offset = {
				x: String(behavior.spawn_offset[0]),
				y: String(behavior.spawn_offset[1]),
				z: String(behavior.spawn_offset[2]),
			};
			draft.bindings = Object.entries(behavior.bindings).map(([name, target]) => ({
				name,
				target,
			}));
        } else if (behavior.kind === 'projectile') {
            const {speed, collision_mask, lifetime_ticks, impact} = behavior.settings;
            draft.lifetime_ticks = String(lifetime_ticks);
            draft.projectile = {
                ...draft.projectile,
                speed: String(speed),
                collisionMask: String(collision_mask),
                impact: !!impact,
                impactCount: String(impact?.count ?? 12),
                impactSprite: impact?.settings.sprite_asset_id ?? '',
                impactLifetime: String(impact?.settings.lifetime_seconds ?? 0.6),
                impactSize: String(impact?.settings.size ?? 0.14),
            };
        } else if (behavior.kind === 'projectile_launcher') {
            const {prefab_path, max_alive, spawn_offset: [x, y, z], action} = behavior.settings;
            draft.prefab_path = prefab_path;
            draft.max_alive = String(max_alive);
            draft.projectile.launchOffset = {x: String(x), y: String(y), z: String(z)};
            draft.projectile.launchAction = action;
		} else {
			draft.actor = behavior.actor;
			if (behavior.kind === 'key_door') {
				draft.key_trigger = behavior.key_trigger;
				draft.door = behavior.door;
				draft.key_visual = behavior.key_visual ?? '';
			} else {
				draft.trigger = behavior.trigger;
				draft.visual = behavior.visual ?? '';
				draft.despawn_owner = behavior.despawn_owner;
			}
		}
	}
	return draft;
}

function particleDraft(settings: ParticleEmitterSettings): ComponentDraft['particle'] {
    return {
        rate_per_second: String(settings.rate_per_second),
        lifetime_seconds: String(settings.lifetime_seconds),
        speed: String(settings.speed),
        spread_degrees: String(settings.spread_degrees),
        gravity: String(settings.gravity),
        size: String(settings.size),
        seed: String(settings.seed),
        r: String(settings.color[0]),
        g: String(settings.color[1]),
        b: String(settings.color[2]),
        sprite_asset_id: settings.sprite_asset_id ?? '',
        linger_on_despawn: settings.linger_on_despawn ?? false,
        environment_time: settings.environment_time ?? false,
		spawn: particleSpawnDraft(settings.spawn_radius),
		motion: particleMotionDraft(settings),
        physics: particleCollisionDraft(settings),
		...(settings.lifetime_curve ? {lifetime_curve: settings.lifetime_curve} : {}),
		...(settings.sprite_blend ? {sprite_blend: settings.sprite_blend} : {}),
		...(settings.sprite_sheet ? {sprite_sheet: settings.sprite_sheet} : {}),
		...(settings.variation ? {variation: settings.variation} : {}),
    };
}

function particleSettings(draft: ComponentDraft['particle']): ParticleEmitterSettings {
	const spawnRadius = particleSpawnRadius(draft.spawn);
	if (spawnRadius === null) throw new Error(PARTICLE_SPAWN_RADIUS_ERROR);
    const physics = particleCollisionSettings(draft.physics);
    if (!physics) throw new Error('Review the particle pool size and collision layers.');
    const value = {
        ...Object.fromEntries(PARTICLE_NUMBER_FIELDS.map(({key, label, min, max}) => [
            key,
            key === 'seed' ? uint(draft[key], label, min, max) : finite(draft[key], label, Math.fround(min), Math.fround(max)),
        ])),
        color: [finite(draft.r, 'Red', 0, 1), finite(draft.g, 'Green', 0, 1), finite(draft.b, 'Blue', 0, 1)],
		...(spawnRadius ? {spawn_radius: spawnRadius} : {}),
		...particleMotionSettings(draft.motion),
        ...physics,
		...(draft.lifetime_curve ? {lifetime_curve: draft.lifetime_curve} : {}),
        ...(draft.sprite_asset_id ? {
            sprite_asset_id: draft.sprite_asset_id,
            ...(draft.sprite_blend ? {sprite_blend: draft.sprite_blend} : {}),
            ...(draft.sprite_sheet ? {sprite_sheet: draft.sprite_sheet} : {}),
        } : {}),
        ...(draft.variation ? {variation: draft.variation} : {}),
        ...(draft.linger_on_despawn ? {linger_on_despawn: true} : {}),
        ...(draft.environment_time ? {environment_time: true} : {}),
    };
    if (!validParticleEmitterSettings(value)) throw new Error('Review the Particle Emitter settings.');
    return value;
}

export function relativeAssetPath(value: string): boolean {
	return (
		value.trim().length > 0 &&
		new TextEncoder().encode(value).length <= 4096 &&
		!/[:\\\p{Cc}]/u.test(value) &&
		!value.startsWith('/') &&
		value.split('/').every((part) => part !== '' && part !== '.' && part !== '..')
	);
}

function uint(value: string, label: string, min: number, max: number): number {
	if (!/^\d+$/.test(value.trim()))
		throw new Error(`${label} must be a whole number from ${min} to ${max}.`);
	const number = Number(value);
	if (!Number.isSafeInteger(number) || number < min || number > max)
		throw new Error(`${label} must be from ${min} to ${max}.`);
	return number;
}

function finite(value: string, label: string, min: number, max: number): number {
	const number = parseF32(value);
	if (number === null || number < min || number > max)
		throw new Error(`${label} must be a finite number from ${min} to ${max}.`);
	return number;
}

export function selectedModelAsset(
	models: readonly ModelAsset[],
	path: string,
	previous?: ComponentRecord,
): ModelAsset | undefined {
	const existing = previous?.data;
	const retainedId = existing?.kind === 'mesh_renderer' && existing.model_path === path
		? existing.asset_id : null;
	return models.find(model => (!model.kind || model.kind === 'model') &&
		(retainedId ? model.asset_id === retainedId : model.path === path));
}

export function componentFromDraft(
	draft: ComponentDraft,
	collider: Collider,
	targets: readonly ComponentTarget[],
	models: readonly ModelAsset[],
	original?: ComponentRecord,
	scriptTypes: readonly ScriptDescriptor[] = [],
	scriptSlots: readonly string[] = [],
	scriptBindings: Readonly<Record<string, string>> = {},
): ComponentRecord {
	const reference = (key: string, label: string): string => {
		if (!targets.some((target) => target.key === key))
			throw new Error(`Choose an existing ${label}.`);
		return key;
	};
	const optionalReference = (key: string, label: string) => (key ? reference(key, label) : null);
	let data: ComponentData;
	if (draft.kind === 'script') {
        const previous = original?.data.kind === 'script' ? original.data.settings : undefined;
		data = {
			kind: 'script',
			settings: scriptSettings(draft.script, scriptTypes, targets, previous, scriptSlots, scriptBindings)
		};
    } else if (draft.kind === 'particle_emitter') {
        data = {kind: 'particle_emitter', settings: particleSettings(draft.particle)};
    } else if (draft.kind === 'light') {
        const {kind, color: {red, green, blue}, intensity, range: rangeText, spot} = draft.light;
        const parsedRange = parseF32(rangeText);
        const range = parsedRange != null && parsedRange > 0 ? parsedRange : null;
        if (kind !== 'directional' && range == null) throw new Error('Light range must be positive.');
        data = {kind: 'light', settings: {
            kind, color: [finite(red, 'Red', 0, 1), finite(green, 'Green', 0, 1), finite(blue, 'Blue', 0, 1)],
            intensity: finite(intensity, 'Intensity', 0, 1_000_000), range: range ?? 10,
            ...(kind === 'spot' ? {spot: spotConeValues(spot)} : {}),
        }};
    } else if (draft.kind === 'sky') {
		data = {kind: 'sky', settings: skyComponentFromDraft(draft.sky)};
	} else if (draft.kind === 'audio_source') {
        const {clipId, gain, loop, playback, bus, spatial, near, far, occlusion, eventKind, signal, eventClip, eventMarker, replacesCue} = draft.audioSource;
        if (clipId && !models.some(asset => asset.kind === 'audio_clip' && asset.asset_id === clipId)) {
            throw new Error('Assign an Audio Clip from this project.');
        }
        const distances = spatial === 'spatial' ?
            {mode: 'spatial' as const, near: finite(near, 'Near distance', 0, 10_000),
                far: finite(far, 'Far distance', 0, 10_000)} : undefined;
        if (distances && distances.far <= distances.near) throw new Error('Far distance must exceed near distance.');
        const surface = draft.audioSource.footstepSurface.trim();
        const event: AudioEventBinding | undefined = playback !== 'on_event' || eventKind === 'none' ? undefined :
            eventKind === 'footstep' ? {kind: eventKind, actor: draft.audioSource.footstepActor.trim(),
                ...(surface ? {surface} : {}), step_cm: uint(draft.audioSource.stepCm, 'Footstep spacing', 10, 500)} :
            eventKind === 'gameplay_signal' ? {kind: eventKind, signal} :
            eventKind === 'project_event' ? {kind: eventKind, name: draft.audioSource.projectEvent.trim()} :
                {kind: eventKind, clip: eventClip, marker: eventMarker};
        if (event?.kind === 'project_event' && !validAudioProjectEventName(event.name)) {
            throw new Error('Enter a project event name with 1–64 letters, digits, dots, dashes or underscores.');
        }
        if (event?.kind === 'animation_marker' && (!eventClip || !eventMarker)) throw new Error('Choose a saved clip and marker.');
        if (event?.kind === 'footstep' && (!/^\S+$/.test(event.actor) || /\s/.test(surface))) {
            throw new Error('Choose a character key and an optional surface key without spaces.');
        }
        if (event && ((loop && event.kind !== 'project_event') || bus !== 'effects')) {
            throw new Error('Event audio uses Effects. Only project events support Loop.');
        }
        const sustained = loop && event?.kind === 'project_event';
        const stop = draft.audioSource.stopEvent.trim();
        if (sustained && (!validAudioProjectEventName(stop) || stop === event.name)) {
            throw new Error('Enter a distinct stop event name for this loop.');
        }
        const fadeIn = sustained ? uint(draft.audioSource.fadeInMs, 'Fade in', 0, 10000) : 0;
        const fadeOut = sustained ? uint(draft.audioSource.fadeOutMs, 'Fade out', 0, 10000) : 0;
        if (event && replacesCue && !clipId) throw new Error('Assign an Audio Clip to replace a legacy cue.');
        const varies = !loop && (event?.kind === 'project_event' || event?.kind === 'footstep');
        const reduction = varies
            ? uint(draft.audioSource.gainReductionPercent, 'Gain reduction', 0, 100) : 0;
        const pitch = varies
            ? uint(draft.audioSource.pitchVariationCents, 'Pitch variation', 0, 200) : 0;
        data = {kind: 'audio_source', settings: {
            ...(sustained ? {stop_event: stop} : {}),
            ...(fadeIn ? {fade_in_ms: fadeIn} : {}),
            ...(fadeOut ? {fade_out_ms: fadeOut} : {}),
            ...(reduction ? {gain_reduction_percent: reduction} : {}),
            ...(pitch ? {pitch_variation_cents: pitch} : {}),
            clip: clipId ? {asset: clipId} : null, gain: finite(gain, 'Gain', 0, 1), loop, playback, bus,
            ...(distances ? {spatial: distances} : {}), ...(event ? {event} : {}),
            ...(occlusion && distances && bus === 'effects' ? {occlusion: true} : {}),
            ...(event && replacesCue ? {replaces_cue: replacesCue} : {}),
        }};
    } else if (draft.kind === 'mesh_renderer') {
		if (!relativeAssetPath(draft.model_path) || draft.model_path === '__no_mesh__')
			throw new Error('Choose an asset-relative model path.');
		const sourceMaterial = original?.data.kind === 'mesh_renderer' && original.data.material?.source_graph
			? original.data.material : null;
		const pbr = pbrMaterialFromDraft(draft.pbr);
		const binding = bindingFromDraft(draft.materialBinding);
		const saturation = draft.saturation.trim() ? finite(draft.saturation, 'Saturation', 0, 1) : undefined;
		const color: Vec4 = sourceMaterial
			? [sourceMaterial.base_color_factor[0], sourceMaterial.base_color_factor[1],
				sourceMaterial.base_color_factor[2], finite(draft.color.a, 'Material A', 0, 1)]
			: draft.tint
			? [
					finite(draft.color.r, 'Material R', 0, 1),
					finite(draft.color.g, 'Material G', 0, 1),
					finite(draft.color.b, 'Material B', 0, 1),
					finite(draft.color.a, 'Material A', 0, 1),
				]
			: [1, 1, 1, 1];
		const previous = original?.data.kind === 'mesh_renderer' && original.data.model_path === draft.model_path
			? original.data : undefined;
		const model = selectedModelAsset(models, draft.model_path, original);
		const mesh = model?.meshes?.find(candidate => candidate.id === draft.mesh_id);
		const assetId = model?.asset_id ?? previous?.asset_id ?? null;
		if (draft.mesh_id && (!assetId || (!mesh && draft.mesh_id !== previous?.mesh_id)))
			throw new Error('Choose a mesh from the selected model.');
		data = {
			kind: 'mesh_renderer',
			model_path: draft.model_path,
			asset_id: assetId,
			mesh_index: mesh?.index ?? (draft.mesh_index.trim()
				? uint(draft.mesh_index, 'Mesh index', 0, 1_000_000)
				: null),
			...(draft.mesh_id ? {mesh_id: draft.mesh_id} : {}),
			material: sourceMaterial || draft.tint || pbr || binding || saturation !== undefined ? {
				base_color_factor: color,
				...(binding ? {binding} : {}),
				...(saturation !== undefined ? {saturation} : {}),
				...(sourceMaterial ? {source_graph: sourceMaterial.source_graph} : {}),
				...(pbr ? {pbr} : {}),
			} : null,
		};
	} else if (draft.kind === 'collider') data = { kind: 'collider', collider };
	else if (draft.kind === 'character_controller') {
		const numbers = Object.fromEntries(
			CONTROLLER_FIELDS.map((field) => [
				field.key,
				field.key.endsWith('_ticks')
					? uint(draft.controller[field.key], field.label, field.min, field.max)
					: finite(draft.controller[field.key], field.label, field.min, field.max),
			]),
		);
		if (!/^[A-Za-z0-9_-]{1,64}$/.test(draft.controller.jump_action))
			throw new Error('Choose the jump action ID from Game Input.');
		let crouch: CharacterControllerSettings['crouch'];
		if (draft.controller.crouch) {
			const action = draft.controller.crouch_action;
			if (!validGameActionId(action) || action === draft.controller.jump_action)
				throw new Error('Choose a crouch action ID distinct from jump in Game Input.');
			const height = finite(draft.controller.crouch_height, 'Crouch height', 0, Number.MAX_VALUE);
			if (height <= Math.max(numbers['step_height'], 2 * numbers['ground_probe']))
				throw new Error('Crouch height must exceed the step height and twice the ground probe.');
			crouch = {action, height, speed: finite(draft.controller.crouch_speed, 'Crouch speed', 0, 100)};
		}
		data = {
			kind: 'character_controller',
			settings: {
				...numbers,
				jump_action: draft.controller.jump_action,
				...(draft.controller.max_slope_degrees.trim() ? {
					max_slope_degrees: finite(draft.controller.max_slope_degrees, 'Maximum slope', 0, 89),
				} : {}),
				...(crouch ? {crouch} : {}),
			} as unknown as CharacterControllerSettings,
		};
	} else if (draft.kind === 'player_controller') {
		const {input, space, control_graph} = draft.playerController;
		if (space !== 'world' && space !== 'camera_relative') throw new Error('Choose a Player movement space.');
		const local = original?.data.kind === 'player_controller' && original.data.settings.local;
		data = {kind: 'player_controller', settings: {
			input, space, local: draft.enabled && local, ...(control_graph ? {control_graph} : {}),
		}};
	} else if (draft.kind === 'animation') {
		if (!validAnimationSettings(draft.animation))
			throw new Error(
				'Review an animation asset, choose its clips, and enter a valid speed ratio.',
			);
		const {environment_time, ...settings} = structuredClone(draft.animation);
		data = {kind: 'animation', settings: environment_time ? {...settings, environment_time} : settings};
	} else if (draft.kind === 'camera') {
		const settings = original?.data.kind === 'camera' ? original.data.settings : undefined;
		data = {kind: 'camera', settings: cameraComponentFromDraft(draft.camera, targets.map(target => target.key), settings)};
    } else if (draft.kind === 'interactable') {
        const {action, reach: reachText} = draft.interactable;
        const reach = parseF32(reachText);
        if (!validGameActionId(action)) throw new Error('Choose a valid game input action ID.');
        if (!validInteractionReach(reach)) throw new Error('Reach must be positive and at most 3 metres.');
        data = {kind: 'interactable', settings: {action, reach}};
	} else if (draft.behavior_kind === 'state_machine') {
		const problem = machineError(draft.machine);
		if (problem) throw new Error(problem);
		for (const input of draft.machine.inputs) {
			reference(input.actor, 'sensor actor');
			reference(input.sensor, 'sensor');
		}
		let surfaces: Set<string> | undefined;
		for (const state of draft.machine.states)
			for (const action of state.on_enter) {
				if ('entity' in action) reference(action.entity, 'action target');
				if (action.kind === 'set_light' &&
					!targets.some(target => target.key === action.entity && machineLightTarget(target)))
					throw new Error('Choose an active object with a Light component.');
				if (action.kind === 'set_surface_height') {
					surfaces ??= new Set(surfaceHeightTargets(targets).map(target => target.key));
					if (!surfaces.has(action.entity))
						throw new Error('Choose an active, unrotated root mesh with a solid box collider and no controller or rigid body.');
				}
				if (action.kind === 'set_material_float' &&
					!targets.some(target => target.key === action.entity && isMaterialTarget(target)))
					throw new Error('Choose a static mesh for the material action.');
			}
		for (const target of machineReferences(draft.machine))
			reference(target.entity, 'component target');
		data = {
			kind: 'native_behavior',
			behavior: { kind: 'state_machine', definition: structuredClone(draft.machine) },
		};
	} else if (draft.behavior_kind === 'key_door') {
		const actor = reference(draft.actor, 'actor');
		const trigger = reference(draft.key_trigger, 'key sensor');
		const door = reference(draft.door, 'door');
		if (new Set([actor, trigger, door]).size !== 3)
			throw new Error('Actor, key sensor and door must be different entities.');
		data = {
			kind: 'native_behavior',
			behavior: {
				kind: 'key_door',
				actor,
				key_trigger: trigger,
				door,
				key_visual: optionalReference(draft.key_visual, 'key visual'),
			},
		};
	} else if (draft.behavior_kind === 'collectible') {
		const actor = reference(draft.actor, 'actor');
		const trigger = reference(draft.trigger, 'trigger');
		if (actor === trigger) throw new Error('Actor and trigger must be different entities.');
		data = {
			kind: 'native_behavior',
			behavior: {
				kind: 'collectible',
				actor,
				trigger,
				visual: optionalReference(draft.visual, 'visual'),
				despawn_owner: draft.despawn_owner,
			},
		};
    } else if (draft.behavior_kind === 'projectile') {
        const previous = original?.data.kind === 'native_behavior' && original.data.behavior.kind === 'projectile'
            ? original.data.behavior.settings.impact?.settings : undefined;
        const {speed, collisionMask, impact, impactCount, impactSprite, impactLifetime, impactSize} = draft.projectile;
        const burst = impact ? {
            count: uint(impactCount, 'Impact particle count', 1, 192),
            settings: {
                ...DEFAULT_PARTICLE_EMITTER, ...previous,
                lifetime_seconds: finite(impactLifetime, 'Impact lifetime', 0.05, 10),
                size: finite(impactSize, 'Impact size', 0.01, 2),
                sprite_asset_id: impactSprite || undefined,
            },
        } : undefined;
        data = {
            kind: 'native_behavior', behavior: {
                kind: 'projectile', settings: {
                    speed: finite(speed, 'Projectile speed', 0.01, 1000),
                    collision_mask: uint(collisionMask, 'Collision layer mask', 0, 0xffff_ffff),
                    lifetime_ticks: uint(draft.lifetime_ticks, 'Lifetime', 1, 1_000_000),
                    ...(burst ? {impact: burst} : {}),
                }
            }
        };
    } else if (draft.behavior_kind === 'projectile_launcher') {
        if (!relativeAssetPath(draft.prefab_path) || !/\.json$/i.test(draft.prefab_path))
            throw new Error('Choose an asset-relative JSON Prop path.');
        const action = draft.projectile.launchAction.trim();
        const {x, y, z} = draft.projectile.launchOffset;
        if (!validGameActionId(action)) throw new Error('Enter a valid Input Action ID.');
        data = {
            kind: 'native_behavior', behavior: {
                kind: 'projectile_launcher', settings: {
                    prefab_path: draft.prefab_path, action,
                    max_alive: uint(draft.max_alive, 'Maximum alive', 1, 128),
                    spawn_offset: [
                        finite(x, 'Spawn offset X', -1000, 1000),
                        finite(y, 'Spawn offset Y', -1000, 1000),
                        finite(z, 'Spawn offset Z', -1000, 1000),
                    ],
                }
            }
        };
	} else {
		if (!relativeAssetPath(draft.prefab_path) || !/\.json$/i.test(draft.prefab_path))
			throw new Error('Choose an asset-relative JSON prefab path.');
		const offset: Vec3 = [
			finite(draft.spawn_offset.x, 'Spawn offset X', -1_000_000, 1_000_000),
			finite(draft.spawn_offset.y, 'Spawn offset Y', -1_000_000, 1_000_000),
			finite(draft.spawn_offset.z, 'Spawn offset Z', -1_000_000, 1_000_000),
		];
		if (
			draft.bindings.length > 32 ||
			draft.bindings.some((binding) => !/^[A-Za-z0-9_-]{1,64}$/.test(binding.name)) ||
			new Set(draft.bindings.map((binding) => binding.name)).size !== draft.bindings.length
		) {
			throw new Error(
				'Use up to 32 unique reference slot names with ASCII letters, digits, underscores or hyphens.',
			);
		}
		const bindings = Object.fromEntries(
			draft.bindings.map((binding) => [
				binding.name,
				reference(binding.target, `target for slot ${binding.name}`),
			]),
		);
		data = {
			kind: 'native_behavior',
			behavior: {
				kind: 'timed_spawner',
				prefab_path: draft.prefab_path,
				interval_ticks: uint(draft.interval_ticks, 'Spawn interval', 1, 1_000_000),
				max_alive: uint(draft.max_alive, 'Maximum alive', 1, 128),
				lifetime_ticks: uint(draft.lifetime_ticks, 'Lifetime', 1, 1_000_000),
				spawn_offset: offset,
				bindings,
			},
		};
	}
	return { id: draft.id, schema_version: 1, enabled: draft.enabled, data };
}
