import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, signal} from '@angular/core';
import {materialFloat} from '../../../../core/editor/material-float.models';
import {type Cue, cueIssue, kinds} from './gameplay-effects';

interface Track {
    cue: Cue;
    index: number;
    title: string;
    start: number;
    duration: number;
    from: number;
    replaced: number;
    repeated: boolean;
}

function fraction(track: Track, tick: number) {
    return track.duration ? Math.min(1, (tick - track.start) / track.duration) : 1;
}

function materialValue(track: Track, tick: number) {
    return track.from + (Number(track.cue.value) - track.from) * fraction(track, tick);
}

// A local preview of one event. Keep original cue numbers and tie order even
// when designers enter later ticks first. Never reorder the editable array.
function tracksFor(cues: Cue[], event: string, reduced: boolean) {
    const tracks: Track[] = [];
    const latest = new Map<string, Track>();
    const ordered = cues.map((cue, index) => ({cue, index})).filter(item => item.cue.event === event)
        .filter(({cue}) => reduced ? cue.kind !== 'lens' && cue.motion !== 'full' : cue.motion !== 'reduced')
        .sort((a, b) => Number(a.cue.tick) - Number(b.cue.tick));
    for (const {cue, index} of ordered) {
        const start = Number(cue.tick);
        const timed = cue.kind === 'material' || cue.kind === 'lens';
        const target = cue.kind === 'burst' || cue.kind === 'lens' ? '' : cue.entity;
        const channel = JSON.stringify([cue.kind, target, cue.kind === 'material' ? cue.parameter : '']);
        const prior = latest.get(channel);
        // The runtime does not restart an ongoing material tween toward the same target.
        const repeated = cue.kind === 'material' && Number(cue.duration) > 0 && !!prior
            && Number(prior.cue.value) === Number(cue.value);
        const label = kinds.find(kind => kind.id === cue.kind)?.label ?? cue.kind;
        const track: Track = {
            cue, index, start, duration: timed && !repeated ? Number(cue.duration) : 0, replaced: Infinity, repeated,
            title: target ? label + ' · ' + target : label,
            from: prior && cue.kind === 'material' ? materialValue(prior, start) : materialFloat(cue.parameter)?.neutral ?? 0,
        };
        if (cue.kind !== 'burst' && cue.kind !== 'audio' && !repeated) {
            if (prior) prior.replaced = start;
            latest.set(channel, track);
        }
        tracks.push(track);
    }
    return tracks;
}

function describe(track: Track, tick: number) {
    if (tick < track.start) return 'In ' + (track.start - tick) + ' ticks';
    if (track.repeated) return 'Same target · no restart';
    if (tick >= track.replaced) return 'Replaced';
    const cue = track.cue;
    switch (cue.kind) {
        case 'audio': return 'Play at event position';
        case 'feedback': return 'Set widget value to ' + cue.value;
        case 'lens': {
            const remaining = 1 - fraction(track, tick);
            return remaining ? (Number(cue.value) * remaining ** 2).toFixed(2) + '° FOV offset' : 'Recovered';
        }
        case 'material':
            return materialFloat(cue.parameter)?.label + ' ' + materialValue(track, tick).toFixed(3) + ' → ' + cue.value;
        case 'burst': return (tick === track.start ? 'Emit ' : 'Emitted ') + cue.count + ' particles';
        case 'light': return cue.enabled ? 'On · intensity ' + cue.intensity : 'Off';
        case 'visible': return cue.visible ? 'Visible' : 'Hidden';
        case 'animation': return 'Started clip ' + cue.clip + (cue.looping ? ' · looping' : '');
        default: return '';
    }
}

@Component({
    selector: 'editor-gameplay-effect-timeline',
    templateUrl: './gameplay-effect-timeline.html',
    styleUrls: ['./builder-fields.scss', './gameplay-effect-timeline.scss'],
})
export class GameplayEffectTimeline {
    readonly cues = input.required<Cue[]>();
    readonly objects = input.required<string[]>();
    readonly events = input.required<string[]>();
    readonly frequency = input.required<number>();
    readonly generation = input.required<number>();
    readonly disabled = input(false);
    readonly reduced = input(false);
    readonly runtimeKeys = input<string[]>([]);
    protected readonly choices = computed(() => this.events().filter(name => this.cues().some(cue => cue.event === name)));
    protected readonly selected = linkedSignal<{choices: string[]; generation: number}, string>({
        source: () => ({choices: this.choices(), generation: this.generation()}),
        computation: (source, previous): string => {
            const last = previous?.value;
            return previous?.source.generation === source.generation && typeof last === 'string' && source.choices.includes(last)
                ? last : source.choices[0] ?? '';
        },
    });
    protected readonly tracks = computed(() => {
        const event = this.selected();
        const runtime = new Set(this.runtimeKeys());
        if (!event || this.cues().some(cue => cue.event === event && cueIssue(cue, this.events(), this.objects(), runtime))) return [];
        return tracksFor(this.cues(), event, this.reduced());
    });
    protected readonly end = computed(() => Math.max(0, ...this.tracks().map(track =>
        Math.min(track.replaced, track.start + track.duration))));
    protected readonly cursor = signal(0);
    protected readonly playing = signal(false);
    protected readonly rows = computed(() => this.tracks().map(track => {
        const length = Math.max(this.end(), 1);
        const span = Math.min(track.duration, track.replaced - track.start);
        return {
            ...track, left: 100 * track.start / length, width: 100 * span / length,
            detail: describe(track, this.cursor()),
            color: ['light', 'burst'].includes(track.cue.kind)
                ? 'color(srgb-linear ' + [track.cue.red, track.cue.green, track.cue.blue].join(' ') + ')' : null,
        };
    }));
    private frame: number | null = null;

    constructor() {
        effect(() => {
            this.generation();
            this.disabled();
            this.tracks();
            this.seek(0);
        });
        inject(DestroyRef).onDestroy(() => this.stop());
    }

    protected seek(tick: number) {
        this.stop();
        this.cursor.set(Math.max(0, Math.min(this.end(), Math.round(tick))));
    }

    protected toggle() {
        if (this.playing()) return this.stop();
        const end = this.end();
        if (this.disabled() || !end) return;
        const start = this.cursor() < end ? this.cursor() : 0;
        this.cursor.set(start);
        this.playing.set(true);
        let first: number | undefined;
        const advance = (time: number) => {
            if (!this.playing()) return;
            first ??= time;
            const tick = start + Math.floor((time - first) * this.frequency() / 1000);
            this.cursor.set(Math.min(tick, end));
            if (tick >= end) this.stop();
            else this.frame = requestAnimationFrame(advance);
        };
        this.frame = requestAnimationFrame(advance);
    }

    private stop() {
        if (this.frame !== null) cancelAnimationFrame(this.frame);
        this.frame = null;
        this.playing.set(false);
    }
}
