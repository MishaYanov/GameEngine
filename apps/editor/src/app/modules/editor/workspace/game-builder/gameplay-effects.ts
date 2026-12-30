import {validMaterialFloat} from '../../../../core/editor/material-float.models';

export const kinds = [
    {id: 'burst', label: 'Particle burst'}, {id: 'visible', label: 'Visibility'},
    {id: 'light', label: 'Light'}, {id: 'animation', label: 'Animation clip'},
    {id: 'material', label: 'Material transition'}, {id: 'lens', label: 'Camera FOV pulse'},
];

export function newCue(event: string, entity: string) {
    return {
        event, entity, tick: '0', kind: 'burst', visible: true, looping: false, clip: '0', enabled: true,
        intensity: '1', count: '12', red: '1', green: '1', blue: '1',
        parameter: 'saturation', value: '1', duration: '0',
    };
}

export type Cue = ReturnType<typeof newCue>;

export function encodeCue(cue: Cue) {
    const {event, kind, entity, visible, looping, enabled, parameter} = cue;
    const color = [Number(cue.red), Number(cue.green), Number(cue.blue)];
    const action = () => {
        switch (kind) {
            case 'lens': return {kind, degrees: Number(cue.value), duration_ticks: Number(cue.duration)};
            case 'burst': return {kind, color, count: Number(cue.count)};
            case 'visible': return {kind, entity, visible};
            case 'light': return {kind, entity, enabled, intensity: Number(cue.intensity), color};
            case 'animation': return {kind, entity, clip_index: Number(cue.clip), looping};
            case 'material': return {kind, entity, parameter, value: Number(cue.value), duration_ticks: Number(cue.duration)};
            default: throw new Error('Unsupported effect type');
        }
    };
    return {event, tick: Number(cue.tick), action: action()};
}

// Reject unknown or malformed response formats rather than rewriting their data.
function matches(actual: unknown, expected: unknown): boolean {
    if (actual === expected) return true;
    if (!actual || !expected || typeof actual !== 'object' || typeof expected !== 'object') return false;
    return Array.isArray(actual) === Array.isArray(expected) && Object.keys(actual).length === Object.keys(expected).length
        && Object.entries(expected).every(([key, value]) => Object.hasOwn(actual, key)
            && matches((actual as Record<string, unknown>)[key], value));
}

export function readCues(raw: unknown): Cue[] | null {
    if (!Array.isArray(raw) || raw.length > 64) return null;
    const cues: Cue[] = [];
    for (const item of raw) {
        if (typeof item?.event !== 'string' || !kinds.some(kind => kind.id === item.action?.kind)) return null;
        const action = item.action;
        const cue = newCue(item.event, action.entity ?? '');
        cue.tick = String(item.tick);
        cue.kind = action.kind;
        if (cue.kind !== 'burst' && cue.kind !== 'lens' && typeof action.entity !== 'string') return null;
        if (cue.kind === 'burst' || cue.kind === 'light') {
            if (!Array.isArray(action.color) || action.color.length !== 3) return null;
            [cue.red, cue.green, cue.blue] = action.color.map(String);
        }
        switch (cue.kind) {
            case 'lens': cue.value = String(action.degrees); cue.duration = String(action.duration_ticks); break;
            case 'burst': cue.count = String(action.count); break;
            case 'light': cue.intensity = String(action.intensity); cue.enabled = action.enabled; break;
            case 'visible': cue.visible = action.visible; break;
            case 'animation': cue.clip = String(action.clip_index); cue.looping = action.looping; break;
            case 'material':
                cue.parameter = action.parameter;
                cue.value = String(action.value);
                cue.duration = String(action.duration_ticks);
                break;
        }
        if (typeof cue.visible !== 'boolean' || typeof cue.looping !== 'boolean' || typeof cue.enabled !== 'boolean'
            || typeof cue.parameter !== 'string' || !matches(item, encodeCue(cue))) return null;
        cues.push(cue);
    }
    return cues;
}

function whole(text: string, maximum: number) {
    return /^\d+$/.test(text) && Number(text) <= maximum;
}

function decimal(text: string, maximum: number) {
    return /^(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(text) && Number(text) <= maximum;
}

export function cueIssue(cue: Cue, events: string[], objects: string[]): string {
    if (!events.includes(cue.event)) return 'Select a declared event.';
    if (!whole(cue.tick, 65535)) return 'Choose a whole tick from 0 to 65535.';
    if (cue.kind !== 'burst' && cue.kind !== 'lens' && !objects.includes(cue.entity)) return 'Select a declared gameplay object.';
    if (cue.kind === 'burst' || cue.kind === 'light') {
        if (![cue.red, cue.green, cue.blue].every(value => decimal(value, 1))) return 'Set each color channel from 0 to 1.';
    }
    switch (cue.kind) {
        case 'lens':
            return decimal(cue.value.replace(/^-/, ''), 45) && whole(cue.duration, 65535) && Number(cue.duration) > 0
                ? '' : 'Choose a pulse from −45 to 45 degrees and 1 to 65535 ticks.';
        case 'burst': return whole(cue.count, 192) && Number(cue.count) > 0 ? '' : 'Choose 1 to 192 particles.';
        case 'light': return decimal(cue.intensity, 1_000_000) ? '' : 'Set the intensity from 0 to 1000000.';
        case 'animation': return whole(cue.clip, 4294967295) ? '' : 'Choose a nonnegative clip index.';
        case 'material':
            if (!whole(cue.duration, 1_000_000)) return 'Choose a duration of 0 to 1000000 ticks.';
            return decimal(cue.value, 16) && validMaterialFloat(cue.parameter, Number(cue.value))
                ? '' : 'Check the value for this material parameter.';
        case 'visible': return '';
        default: return 'Choose an effect type.';
    }
}
