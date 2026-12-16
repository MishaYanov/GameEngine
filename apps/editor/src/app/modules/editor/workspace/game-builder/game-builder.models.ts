import {DEFAULT_GAME_INPUT, type GameInputProfile} from '../../../../core/game-input/game-input.models';
import type {ModelAsset} from '../../../../core/editor/editor.models';
import type {GameProfile} from './project-start';

export const steps = ['player', 'camera', 'input', 'spawn', 'map', 'lighting'] as const;
export type Step = typeof steps[number] | 'npc' | 'objective' | 'supplies' | 'animation';
export const labels: Record<Step, string> = {
    player: 'Player', camera: 'Player Camera', input: 'Input Maps',
    spawn: 'Spawning', map: 'Map', lighting: 'Lighting', npc: 'NPC follower',
    objective: 'Key & door', supplies:'Supply pickup', animation:'Movement animation',
};

export const presets = {
    room: 'Empty room', courtyard: 'Courtyard', course: 'Obstacle course',
    platform: 'Platform', connected: 'Connected rooms', sketch: 'Sketch grid', selection: 'Captured selection',
};
export type Preset = keyof typeof presets;
export type Point = [number, number, number];

export interface CapturedObject {
    model_path: string;
    asset_id: string | null;
    mesh_index: number | null;
    mesh_id: string | null;
    name: string;
}

export interface BuilderDraft {
    profile: GameProfile;
    steps: Step[];
    player_key: string | null;
    walk_speed: number;
    acceleration: number;
    gravity: number;
    jump_speed: number;
    fov_degrees: number;
    eye_height: number;
    smoothing: number;
    bob: number;
    camera_distance: number;
    camera_pitch: number;
    movement: GameInputProfile['movement'] | null;
    jump_key: string;
    input_asset: string | null;
    spawn: Point;
    yaw_degrees: number;
    preset: Preset;
    width: number;
    depth: number;
    wall_height: number;
    cell_size: number;
    grid: string[];
    origin: Point;
    rotation_degrees: number;
    scale: number;
    objects: CapturedObject[];
    replace_map: boolean;
    npc_start: Point;
    npc_destination: Point;
    npc_speed: number;
    npc_arrival: number;
    npc_companion: boolean;
    npc_patrol: {wait_seconds: number; pause_distance: number} | null;
    supply_position: Point;
    animation_target: string | null;
    animation_clips: [number, number, number];
    key_position: Point;
    door_position: Point;
}

export function defaultDraft(): BuilderDraft {
    return {
        profile: 'fps', steps: [...steps], player_key: null, walk_speed: 4, acceleration: 30,
        gravity: 20, jump_speed: 7, fov_degrees: 70, eye_height: 1.62, smoothing: .08, bob: .025,
        camera_distance: 5, camera_pitch: 18, npc_arrival: .15, npc_companion: false, npc_patrol: null,
        supply_position: [2,0,1], animation_target:null, animation_clips:[0,1,2],
        movement: DEFAULT_GAME_INPUT.movement, jump_key: 'space', input_asset: null,
        spawn: [0, 0, 0], yaw_degrees: 0, preset: 'room', width: 16, depth: 16,
        wall_height: 3, cell_size: 2, grid: [], origin: [0, 0, 0], rotation_degrees: 0, scale: 1,
        objects: [], replace_map: false, npc_start: [-2, 0, -2], npc_destination: [2, 0, -2], npc_speed: 2,
        key_position: [0, 0, -2], door_position: [0, 0, -5],
    };
}

/** Position profile objects relative to the player when a World Builder map already supplies the ground. */
export function placeOnWorld(draft: BuilderDraft, spawn: Point): BuilderDraft {
    const move = (point: Point): Point => [
        spawn[0] + (point[0] - draft.spawn[0]),
        spawn[1] + (point[1] - draft.spawn[1]),
        spawn[2] + (point[2] - draft.spawn[2]),
    ];
    return {
        ...draft, spawn,
        supply_position: move(draft.supply_position),
        key_position: move(draft.key_position),
        door_position: move(draft.door_position),
        npc_start: move(draft.npc_start),
        npc_destination: move(draft.npc_destination),
    };
}

export interface DesignChange {
    id: string;
    markdown: string;
    expected_hash: string;
}

export interface Proposal {
    id: string;
    summary: string;
    world?: unknown;
    draft: BuilderDraft | null;
    design: DesignChange | null;
}

export type Readiness = Record<Step, boolean> & {player_key: string | null};
export type Status = Readiness & {allow_proposals: boolean; pending: Proposal | null; current: BuilderDraft; profiles?: BuilderDraft[]};
export interface Review {
    changes: string[];
    warnings: string[];
    created: number;
    updated: number;
    removed: number;
    preview_hash: string;
    status: Readiness;
}

export interface BlueprintSummary {
    id: string;
    name: string;
    description: string;
    tags: string[];
    hash: string;
    preset?: Preset;
    steps?: Step[];
    grid?: string[];
}

export interface Dependency {
    id: string | null;
    path: string;
    kind: string;
    missing: boolean;
}

export interface Blueprint extends BlueprintSummary {
    draft: BuilderDraft;
    dependencies: Dependency[];
}

/** A partial recipe must not depend on assets referenced only by omitted steps. */
export function recipe(draft: BuilderDraft, selected = draft.steps): BuilderDraft {
    const layout = selected.includes('map');
    return {
        ...draft, steps: selected,
        player_key: selected.includes('player') ? draft.player_key : null,
        animation_target: selected.includes('animation') ? draft.animation_target : null,
        input_asset: selected.includes('input') ? draft.input_asset : null,
        grid: layout && draft.preset === 'sketch' ? draft.grid : [],
        objects: layout && draft.preset === 'selection' ? draft.objects : [],
        preset: layout ? draft.preset : 'room',
        replace_map: layout && draft.replace_map,
    };
}

export function remapAsset(draft: BuilderDraft, dependency: Dependency, asset: ModelAsset): BuilderDraft {
    return {...draft, objects: draft.objects.map(object => {
        if (object.model_path !== dependency.path && (!dependency.id || object.asset_id !== dependency.id)) return object;
        const match = asset.meshes?.find(mesh => mesh.index === object.mesh_index);
        return {...object, asset_id: asset.asset_id ?? null, model_path: asset.path, mesh_id: match?.id ?? null};
    })};
}

export type BuilderTool = 'input' | 'lighting' | 'camera' | 'physics' | 'scene' | 'flow' | 'assets' | 'terrain' |
    'inspector' | 'ui-workspace' | 'play' | 'validate' | 'animation-workspace' | 'animation-controller' |
    'audio-workspace' | 'behavior-workspace' | 'controls-graph' | 'world-map' | 'create_sky' | 'create_audio_source' |
    'browse_models' | 'browse_props';

interface ToolGroup {
    label: string;
    hint: string;
    actions: [BuilderTool, string][];
}

export const optionalTools: ToolGroup[] = [
    {label: 'Character & animation', hint: 'Choose a model, map compatible clips to states and set transitions.',
        actions: [['browse_models', 'Models'], ['animation-workspace', 'Animation'], ['animation-controller', 'Animator']]},
    {label: 'NPCs & navigation', hint: 'Set up a character controller, then bake walkable floors and assign a destination in Scene Information.',
        actions: [['browse_props', 'Character props'], ['inspector', 'Components'], ['scene', 'NPC navigation']]},
    {label: 'Gameplay & objectives', hint: 'Attach interactions, timed spawning and behaviors to an object. Link scenes for progression.',
        actions: [['behavior-workspace', 'Behavior'], ['inspector', 'Components'], ['flow', 'Scene flow']]},
    {label: 'Environment & terrain', hint: 'Edit the terrain and foliage, sky, lighting and collision rules.',
        actions: [['world-map', 'World'], ['create_sky', 'Add sky'], ['lighting', 'Environment'], ['physics', 'Physics layers']]},
    {label: 'Interface & audio', hint: 'Set up a HUD, prompts and sound sources.',
        actions: [['ui-workspace', 'UI Editor'], ['create_audio_source', 'Add audio source'], ['audio-workspace', 'Audio']]},
];
