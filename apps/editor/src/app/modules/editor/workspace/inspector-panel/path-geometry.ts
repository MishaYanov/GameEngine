import {CommandBuilder, type Collider, type EditorCommand, type EditorSnapshot, type ModelAsset,
    type Transform, type Vec3} from '../../../../core/editor/editor.models';
import type {EditorService} from '../../../../core/editor/editor.service';
import {between, distribute} from './path-placement';

export type PathKind = 'wall' | 'obstacle' | 'landmark' | 'trigger';
export interface PathRecipe {
    readonly kind: PathKind;
    readonly count: number;
    readonly width: number;
    readonly height: number;
    readonly points: readonly Vec3[];
    readonly closed: boolean;
    readonly smooth: boolean;
}

export interface PathRun {
    readonly generation: number;
    readonly scene: string;
    readonly keys: readonly string[];
    readonly recipe: PathRecipe;
}

export class PathRollbackError extends Error {
    constructor(readonly generation: number, readonly scene: string, readonly label: string, error: unknown, rollback: unknown) {
        super(String(error) + '. Cancellation failed. Use Discard edit to retry. ' + String(rollback));
    }
}

const names = {wall: 'Wall segment', obstacle: 'Obstacle', landmark: 'Landmark', trigger: 'Trigger'};

/** The path runs through the centres. Wall boxes span consecutive samples with local Z along each chord. */
export function pathGeometry(recipe: PathRecipe) {
    const {points, kind, count, width, height, closed, smooth} = recipe;
    if (!Object.hasOwn(names, kind) || !Number.isInteger(count) || count < 2 || count > 64) return 'Use 2 to 64 objects.';
    if (![width, height].every(value => value >= 0.01 && value <= 1000)) return 'Use dimensions between 0.01 and 1000.';
    const wall = kind === 'wall';
    if (wall && points.some(point => point[1] !== points[0][1])) return 'Wall segments need a level path. Match the Y values.';
    if (wall && closed && count < 3) return 'Use at least three wall segments for a loop.';
    const plan = distribute(points, closed, count + (wall && !closed ? 1 : 0), smooth);
    if (!plan) return 'Check the path points.';
    const transforms: Transform[] = [];
    for (let i = 0; i < count; i++) {
        const start = plan.positions[i];
        const end = plan.positions[(i + 1) % plan.positions.length];
        const dx = end[0] - start[0], dz = end[2] - start[2];
        const length = Math.hypot(dx, dz);
        if (wall && (length < 0.01 || length > 1000)) return 'Use wall segments between 0.01 and 1000 units long.';
        const sphere = kind === 'landmark' || kind === 'trigger';
        transforms.push({
            position: wall ? between(start, end, 0.5) : start,
            rotation: [0, wall ? Math.atan2(dx, dz) : 0, 0],
            scale: [width, sphere ? width : height, wall ? length : width],
        });
    }
    if (new Set(transforms.map(item => item.position.join(','))).size !== count) return 'Separate overlapping object centres.';
    return {transforms, path: wall ? [...plan.positions, ...(closed ? [plan.positions[0]] : [])] : plan.path};
}

function collision(kind: PathKind, snapshot: EditorSnapshot): Collider | null {
    if (kind === 'landmark') return null;
    if (kind === 'trigger') {
        const layer = snapshot.project.physics_layers?.layers.find(item => item.id === 'trigger' && !item.archived);
        return {kind: 'sphere', offset: [0, 0, 0], radius: 0.5,
            interaction: {sensor: true, layers: 2 ** (layer?.bit ?? 0), mask: 0xffffffff}};
    }
    return {kind: 'oriented_box', offset: [0, 0, 0], half_extents: [0.5, 0.5, 0.5]};
}

/** Native code assigns every key. Fail closed on any change of scene, revision, or transaction owner. */
export async function createPathRun(editor: EditorService, captured: EditorSnapshot, generation: number,
    recipe: PathRecipe, transforms: readonly Transform[], stopped: () => boolean): Promise<PathRun> {
    const scene = captured.active_scene_id;
    const label = 'Generate path ' + recipe.kind + 's (revision ' + captured.revision + ')';
    const keys: string[] = [];
    let revision = captured.revision;
    let asset: ModelAsset | undefined;
    function check(transaction: string | null) {
        const now = editor.snapshot();
        if (!now || stopped() || editor.workspaceGeneration() !== generation || now.active_scene_id !== scene ||
            now.mode !== 'edit' || now.revision !== revision || now.transaction !== transaction) {
            throw new Error('Scene changed during path generation. Review the preview again.');
        }
        return now;
    }
    async function send(command: EditorCommand) {
        check(command.type === 'begin_transaction' ? null : label);
        const snapshot = await editor.execute(command, generation, revision);
        revision = snapshot.revision;
        return snapshot;
    }
    if (recipe.kind !== 'trigger') {
        const scope = await editor.authoringScope(generation);
        check(null);
        if (scope.revision !== revision) throw new Error('Review the path after the scene changes.');
        const registration = await editor.ensurePrimitive(recipe.kind === 'landmark' ? 'sphere' : 'cube', scope);
        asset = registration.asset;
        revision = registration.snapshot.revision;
    }
    check(null);
    const known = new Set(captured.document.entities.map(item => item.key));
    const collider = collision(recipe.kind, captured);
    try {
        await send(CommandBuilder.begin(label));
        for (const transform of transforms) {
            const name = names[recipe.kind] + ' ' + (keys.length + 1);
            const spawned = await send(asset ? {type: 'spawn', entity: {
                name, transform, model_path: asset.path, asset_id: asset.asset_id,
            }} : {type: 'create_empty'});
            const [key] = spawned.selection;
            if (!key || spawned.selection.length !== 1 || known.has(key) ||
                !spawned.document.entities.some(item => item.key === key)) throw new Error('Missing generated object identity.');
            keys.push(key);
            known.add(key);
            if (!asset) await send(CommandBuilder.rename(key, name));
            if (collider) await send(CommandBuilder.collider(key, collider));
        }
        if (!asset) await send(CommandBuilder.transforms(keys.map((key, i) => ({key, transform: transforms[i]}))));
        await send(CommandBuilder.select(keys));
        await send(CommandBuilder.commit());
        return {generation, scene, keys, recipe};
    } catch (error) {
        const now = editor.snapshot();
        if (editor.workspaceGeneration() === generation && now?.active_scene_id === scene && now.transaction === label) {
            try {
                await editor.execute(CommandBuilder.cancel(), generation, now.revision);
            } catch (rollback) {
                throw new PathRollbackError(generation, scene, label, error, rollback);
            }
        }
        throw error;
    }
}
