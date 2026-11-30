import type {Vec3} from '../../../../core/editor/editor.models';
import type {FoliageDraft, FoliagePreview, WorldClearPreview} from '../../../../core/editor/world-authoring.models';

export interface AgentAssetTarget {
    readonly id: string;
    readonly label: string;
    readonly path: string;
}

export interface CreationBrief {
    readonly goal: string;
    readonly keep: string;
    readonly doneWhen: string;
}

export type AgentIntent = 'explain' | 'plan' | 'diagnose' | 'suggest_edit';

const INTENT_INSTRUCTIONS: Readonly<Record<AgentIntent, string>> = {
    explain: '',
    plan: 'Plan the work in short steps with a Play check.',
    diagnose: 'Diagnose using observed data. Say what still needs checking.',
    suggest_edit: 'If a scene edit fits, add one fenced scene-edit code block with one line: Rename this to NAME, Move this by X,Y,Z, Move this to X,Y,Z, Place a point light at X,Y,Z, or Thin foliage within N metres of this trail. Keep ASSET. Otherwise give manual steps.',
};

export type AgentCheckStatus = 'unrun' | 'passed' | 'failed';

export interface AgentTask {
    readonly brief: CreationBrief;
    readonly check: AgentCheckStatus;
}

export const EMPTY_AGENT_BRIEF: CreationBrief = {goal: '', keep: '', doneWhen: ''};
export const MAX_BRIEF_FIELD = 400;
export const MAX_AGENT_PROMPT = 512;

export interface AgentTarget {
    readonly key: string;
    readonly name: string;
    readonly path: string;
    readonly position: Vec3;
    readonly component_kinds: readonly string[];
    readonly editable: boolean;
}

export type AgentObjectOperation =
    | {readonly kind: 'move_by'; readonly delta: Vec3}
    | {readonly kind: 'move_to'; readonly position: Vec3}
    | {readonly kind: 'rename'; readonly name: string}
    | {readonly kind: 'create_point_light'; readonly name: string; readonly position: Vec3};

export type AgentOperation = AgentObjectOperation | {
    readonly kind: 'place_foliage';
    readonly draft: FoliageDraft;
    readonly preview_hash: string;
} | {
    readonly kind: 'thin_foliage';
    readonly world: string;
    readonly cell_ids: readonly string[];
    readonly trail_key: string;
    readonly within_metres: number;
    readonly keep_asset_ids: readonly string[];
};

export interface InterpretedEdit {
    readonly target: string;
    readonly operation: AgentObjectOperation;
}

export interface AgentPlayObservation {
    readonly scene_id: string;
    readonly simulation_tick: number;
    readonly run_id: string;
    readonly targets: readonly AgentTarget[];
    readonly truncated: boolean;
}

export interface AgentObjectValues {
    readonly name: string;
    readonly position: Vec3;
}

export interface AgentProposedChange {
    readonly key: string;
    readonly name: string;
    readonly path: string;
    readonly before: AgentObjectValues | null;
    readonly after: AgentObjectValues;
}

export interface AgentProposal {
    readonly workspace_generation: number;
    readonly revision: number;
    readonly scene_id: string;
    readonly request_id: string;
    readonly changes: readonly AgentProposedChange[];
    readonly foliage_placement?: Pick<FoliagePreview, 'placements' | 'rejected'>;
    readonly world_clear?: Omit<WorldClearPreview, 'preview_hash'> & { readonly trail_key: string };
}

export function compileAgentPrompt(
    question: string, brief: CreationBrief, asset: AgentAssetTarget | null, playMoment?: string | null,
    markedPoints: readonly Vec3[] = [], intent: AgentIntent = 'explain',
): string {
    const lines = [question.trim()];
    if (asset) lines.push('Asset: ' + asset.label + ' (' + asset.path + ')');
    if (playMoment) lines.push('Play observation: ' + playMoment);
    if (markedPoints.length) lines.push('Marked world XYZ: ' + markedPoints.map(formatScenePoint).join(' to '));
    if (brief.goal.trim()) lines.push('Goal: ' + brief.goal.trim());
    if (brief.keep.trim()) lines.push('Keep: ' + brief.keep.trim());
    if (brief.doneWhen.trim()) lines.push('Done when: ' + brief.doneWhen.trim());
    lines.push(INTENT_INSTRUCTIONS[intent]);
    return lines.filter(Boolean).join('\n');
}

export function formatScenePoint(point: Vec3): string {
    return point.map(value => Number(value.toFixed(2))).join(', ');
}

const NUMBER = /^[+-]?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?$/i;

export function parsePosition(value: string): Vec3 | null {
    const chunks = value.trim().replace(/^[([]\s*|\s*[)\]]$/g, '').split(/[\s,]+/);
    if (chunks.length !== 3 || !chunks.every(chunk => NUMBER.test(chunk))) return null;
    const [x, y, z] = chunks.map(Number);
    return [x, y, z].every(Number.isFinite) ? [x, y, z] : null;
}

/** A local draft helper for explicit transforms and renames, using no model authority. */
export function interpretSceneEdit(prompt: string, markedPoints: readonly Vec3[] = []): InterpretedEdit | null {
    const pointLight = /^(?:place|create|add)\s+(?:a\s+)?point light\s+(?:at\s+)?(.*)$/i.exec(prompt.trim());
    if (pointLight) {
        const at = pointLight[1];
        const marked = /^(?:here|(?:the )?mark(?:ed point)?)$/i.test(at);
        const position = marked ? markedPoints.at(-1) : parsePosition(at);
        return position ? {target: '', operation: {kind: 'create_point_light', name: 'Point Light', position}} : null;
    }
    const rename = /^rename\s+(?:(.+?)\s+)?to\s+(.+)$/i.exec(prompt.trim());
    if (rename) {
        const name = unquote(rename[2]).trim();
        return name && [...name].length <= 128 && !/\p{Cc}/u.test(name)
            ? {target: targetName(rename[1]), operation: {kind: 'rename', name}} : null;
    }
    const move = /^move\s+(?:(.+?)\s+)?(by|to)\s+(.+)$/i.exec(prompt.trim());
    if (!move) return null;
    const vector = parsePosition(move[3]);
    if (!vector) return null;
    return {target: targetName(move[1]), operation: move[2].toLowerCase() === 'by'
        ? {kind: 'move_by', delta: vector} : {kind: 'move_to', position: vector}};
}

export function interpretFoliageClearance(prompt: string): { distance: number; keep: string } | null {
    const match = /^thin\s+.+?\s+within\s+(\d+(?:\.\d+)?)\s*(?:metres?|meters?|m)\s+of\s+(?:this|the)\s+trail\s*[.!]?\s*(?:keep\s+(.+))?$/i.exec(prompt.trim());
    if (!match) return null;
    const distance = Number(match[1]);
    const keep = (match[2] ?? '').trim().replace(/^the\s+/i, '').replace(/[.!]$/, '');
    return distance >= 0.05 && distance <= 64 ? {distance, keep} : null;
}

/** Extract one supported suggestion. The Editor still resolves and validates it before showing a preview. */
export function readSuggestedSceneEdit(answer: string): string | null {
    const matches = [...answer.matchAll(/^```scene-edit\s*\r?\n([^\r\n]{1,240})\r?\n```\s*$/gm)];
    return matches.length === 1 && (interpretSceneEdit(matches[0][1]) || interpretFoliageClearance(matches[0][1])) ? matches[0][1].trim() : null;
}

function targetName(value: string | undefined): string {
    const text = unquote(value?.trim() ?? '');
    return /^(?:this(?: object)?|it|(?:the )?selection)$/i.test(text) ? '' : text;
}

function unquote(value: string): string {
    const first = value[0];
    return value.length > 1 && (first === '"' || first === "'") && value.at(-1) === first
        ? value.slice(1, -1) : value;
}

export function readAgentTask(value: unknown): AgentTask | null {
    if (!value || typeof value !== 'object' || !('brief' in value) || !('check' in value)) return null;
    const {brief, check} = value;
    if (!brief || typeof brief !== 'object' ||
        (check !== 'unrun' && check !== 'passed' && check !== 'failed')) return null;
    if (!('goal' in brief) || !('keep' in brief) || !('doneWhen' in brief)) return null;
    if (typeof brief.goal !== 'string' || typeof brief.keep !== 'string' || typeof brief.doneWhen !== 'string' ||
        [brief.goal, brief.keep, brief.doneWhen].some(item => item.length > MAX_BRIEF_FIELD)) return null;
    return {brief: {goal: brief.goal, keep: brief.keep, doneWhen: brief.doneWhen}, check};
}
