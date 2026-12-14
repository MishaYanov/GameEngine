import type {BuilderDraft} from '../game-builder/game-builder.models';

export const bucketKinds = ['ground', 'grass', 'trees', 'rocks', 'mountains', 'walls', 'paths', 'structures', 'custom'] as const;
export const tools = ['select', 'point', 'line', 'area', 'brush', 'erase'] as const;
export type WorldStarter = 'forest' | 'village' | 'crossroads';
export type Tool = typeof tools[number];
export type Kind = typeof bucketKinds[number];
export type Pair = [number, number];
export type Position = [number, number, number];
export type Bounds = [number, number, number, number];
export interface BucketEntry {
    id: string;
    asset: string;
    mesh?: string | null;
    weight: number;
    scale: Pair;
    yaw: Pair;
    radius: number;
    role: string;
    length: number;
    depth?: number;
    floors?: number;
}
export interface AssetBucket {
    id: string;
    name: string;
    kind: Kind;
    entries: BucketEntry[];
}
export interface Layer {
    id: string;
    name: string;
    enabled: boolean;
    bucket: string;
}
export interface Assignment { bucket: string; asset: string; reroll: number }
export interface ControlPoint extends Assignment { id: string; x: number; z: number }
export interface Drawing extends Assignment {
    id: string;
    layer: string;
    kind: Exclude<Tool, 'select'>;
    points: ControlPoint[];
    holes: ControlPoint[][];
    border: string;
    width: number;
    shoulder: number;
    road?: 'street' | 'bridge' | 'river' | '';
    transition?: number;
    flow?: number;
    density: number;
    spacing: number;
    height: number;
    falloff: number;
    roughness: number;
    cluster: number;
    slope: Pair;
    elevation: Pair;
    moisture: Pair;
    surface: string;
}
export interface Pin {
    id: string;
    drawing: string;
    entry: string;
    position: Position | null;
    yaw?: number | null;
    scale?: number | null;
    fixed: boolean;
    detached: boolean;
    reroll: number;
}
export interface WorldRecipe {
    schema_version: 1;
    id: string;
    name: string;
    seed: number;
    bounds: Bounds;
    grid: number;
    terrain: boolean;
    tile_size: number;
    erosion: number;
    buckets: AssetBucket[];
    layers: Layer[];
    drawings: Drawing[];
    pins: Pin[];
}
export interface Placement {
    id: string;
    drawing: string;
    segment: string;
    bucket: string;
    entry: string;
    position: Position;
    scale: number;
    yaw: number;
}
export interface ChangeCounts { added: number; moved: number; removed: number; preserved: number }
export interface WorldReview extends ChangeCounts {
    asset_bytes?: number;
    batch_objects?: number;
    state: 'pending' | 'ready' | 'failed';
    preview_hash: string;
    error?: string;
    placements: Placement[];
    warnings: string[];
    blocked: string[];
    skipped: number;
    batches: number;
    tiles: number;
    has_view: boolean;
    layers?: (ChangeCounts & {id: string})[];
}
export interface WorldProposal {
    id: string;
    summary: string;
    world: WorldRecipe;
    citations?: {id: string; hash: string; line: number}[];
}
export interface WorldStatus {
    forest: WorldRecipe;
    village?: WorldRecipe;
    crossroads?: WorldRecipe;
    current: WorldRecipe | null;
    scene: string;
    allow_proposals: boolean;
    pending: WorldProposal | null;
}
export interface Library {
    worlds: {id: string; name: string; hash: string; description: string; tags: string[]; thumbnail: Pair[]}[];
    buckets: {id: string; name: string; hash: string; kind: Kind; count: number}[];
}
export interface WorldFile {
    recipe: WorldRecipe;
    description: string;
    tags: string[];
    hash: string;
    missing: string[];
    changed_buckets: string[];
}
export interface BucketFile { bucket: AssetBucket; hash: string; missing: string[] }

export const palette: Record<Kind, string> = {
    grass: '#b8d876', trees: '#74c899', ground: '#cfb786', rocks: '#a2b6ca', paths: '#efc085',
    mountains: '#c5b4e4', walls: '#e09d8c', structures: '#88b8fd', custom: '#80d0d7',
};
export function uid(): string {
    return crypto.randomUUID();
}
export function title(text: string): string {
    return text.charAt(0).toUpperCase() + text.slice(1);
}
export function point(x: number, z: number): ControlPoint {
    return {x, z, id: uid(), bucket: '', asset: '', reroll: 0};
}
export function entry(asset: string, kind: Kind): BucketEntry {
    const role = asset === 'starter:gate' ? 'gate' : asset === 'starter:post' ? 'corner' : 'body';
    return {id: uid(), asset, mesh: null, weight: 1, role, scale: [1, 1], yaw: [0, 360],
        length: isBuilding(asset) ? 6 : role === 'gate' ? 3 : 2, radius: kind === 'grass' ? .12 : kind === 'walls' ? .15 : .5};
}
export function isBuilding(asset: string): boolean {
    return asset === 'starter:cottage' || asset === 'starter:workshop';
}
export function shape(kind: Drawing['kind'], layer: Layer, points: ControlPoint[], bucket?: AssetBucket): Drawing {
    const grass = bucket?.kind === 'grass';
    const ridge = bucket?.kind === 'mountains';
    return {id: uid(), layer: layer.id, kind, points, holes: [], bucket: '', border: '', asset: '', reroll: 0,
        width: ridge ? 10 : 2, shoulder: .5, density: grass ? .6 : .1, spacing: grass ? .3 : 1,
        height: 6, falloff: 1, roughness: .1, cluster: 3, slope: [0, 90], elevation: [-10000, 10000],
        moisture: [0, 1], surface: ''};
}
export function blank(forest: WorldRecipe): WorldRecipe {
    const trees = forest.buckets.find(item => item.kind === 'trees') ?? forest.buckets[0];
    return {...forest, id: uid(), name: 'Untitled world', erosion: 0,
        drawings: [], pins: [], layers: [{id: uid(), name: 'Landscape', enabled: true, bucket: trees?.id ?? ''}]};
}
export function assignedBucket(world: WorldRecipe, drawing: Drawing): AssetBucket | undefined {
    return world.buckets.find(item => item.id ===
        (drawing.bucket || world.layers.find(layer => layer.id === drawing.layer)?.bucket));
}

export function remapMembership<T extends {id: string}>(list: T[], id: string, patch: Partial<T>): T[] {
    return list.map(item => item.id === id ? {...item, ...patch} : item);
}

/** The original sketch remains editable in Game Builder. No actors are copied into streamed cells. */
export function fromSketch(forest: WorldRecipe, sketch: BuilderDraft): WorldRecipe {
    const rows = sketch.grid;
    if (!rows.length || !rows[0].length || rows.every(row => /^\.+$/.test(row))) {
        throw new Error('Paint at least one cell in Game Builder first.');
    }
    const [ox, , oz] = sketch.origin;
    const size = sketch.cell_size * sketch.scale;
    const angle = sketch.rotation_degrees * Math.PI / 180;
    const [c, s] = [Math.cos(angle), Math.sin(angle)];
    const centre = (i: number, j: number) => {
        const x = (i - rows[0].length / 2) * size;
        const z = (j - rows.length / 2) * size;
        return point(ox + x * c + z * s, oz + z * c - x * s);
    };
    const world = blank(forest);
    world.name = 'Sketch landscape';
    const padding = Math.hypot(rows.length, rows[0].length) * size / 2 + size;
    const half = Math.ceil(padding * 2 / world.tile_size) * world.tile_size / 2;
    world.bounds = [ox - half, oz - half, ox + half, oz + half];
    const layer = (name: string, kind: Kind, asset: string) => {
        const item = entry('starter:' + asset, kind);
        if (kind === 'walls') {
            // The built-in straight piece spans two metres. Fit its length to the transformed grid.
            const count = Math.max(1, Math.round(size / 2));
            item.length = size / count;
            item.scale = [item.length / 2, item.length / 2];
        }
        const id = uid();
        world.buckets.push({id, name, kind, entries: [item]});
        return {id: uid(), bucket: id, enabled: true, name};
    };
    const floors = layer('Floor', 'ground', 'dirt');
    const walls = layer('Walls', 'walls', 'wall');
    const obstacles = layer('Obstacles', 'structures', 'crate');
    const openings = {id: uid(), name: 'Clearances', bucket: '', enabled: true};
    world.layers = [openings, walls, obstacles, floors];
    // Group identical spans between rows to keep a large filled floor inexpensive.
    const consumed = rows.map(row => Array.from(row, cell => cell === '.'));
    for (let z = 0; z < rows.length; z++) {
        for (let x = 0; x < rows[z].length; x++) {
            if (!consumed[z][x]) {
                let end = x + 1;
                while (end < rows[z].length && !consumed[z][end]) end++;
                let bottom = z + 1;
                while (bottom < rows.length && consumed[bottom].slice(x, end).every(item => !item)) bottom++;
                for (let row = z; row < bottom; row++) consumed[row].fill(true, x, end);
                world.drawings.push(shape('area', floors, [centre(x, z), centre(end, z), centre(end, bottom), centre(x, bottom)]));
            }
            const cell = rows[z][x];
            if (cell === 'w') {
                const horizontal = rows[z][x - 1] === 'w' || rows[z][x + 1] === 'w';
                const line = horizontal ? [centre(x, z + .5), centre(x + 1, z + .5)]
                    : [centre(x + .5, z), centre(x + .5, z + 1)];
                world.drawings.push(shape('line', walls, line));
            }
            if (cell === 'o') world.drawings.push(shape('point', obstacles, [centre(x + .5, z + .5)]));
            if ('esng'.includes(cell)) world.drawings.push({...shape('erase', openings, [centre(x + .5, z + .5)]),
                id: (cell === 's' ? 'spawn-' : 'clearance-') + uid(), width: Math.max(.25, Math.min(40, size))});
        }
    }
    return world;
}
