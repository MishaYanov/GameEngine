import {Component, computed, DestroyRef, inject, signal} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';

const metrics = [
    {label: 'UI frame interval · p95', unit: 'ms', digits: 1},
    {label: 'GPU time', unit: 'ms', digits: 2},
    {label: 'Draw calls', unit: '', digits: 0},
    {label: 'Triangles', unit: '', digits: 0},
    {label: 'Instances', unit: '', digits: 0},
    {label: 'Editor working set', unit: 'MiB', digits: 1},
] as const;
type Sample = readonly (number | null)[];

export function framePercentile(intervals: readonly number[]): number | null {
    if (!intervals.length) return null;
    return [...intervals].sort((a,b) => a-b)[Math.ceil(intervals.length * .95)-1];
}

export function graphPath(values: readonly (number | null)[]): string {
    const max = Math.max(1, ...values.map((v) => v ?? 0));
    return values
        .map((value, i) =>
            value === null
                ? ''
                : `${values[i - 1] == null ? 'M' : 'L'}${60 - values.length + i},${(29 - (28 * value) / max).toFixed(2)}`,
        )
        .join(' ');
}

@Component({
    selector: 'editor-performance-panel',
    template: `
        <div>
            <button type="button" (click)="paused.set(!paused())">{{ paused() ? 'Resume' : 'Pause' }}</button>
            <button type="button" (click)="samples.set([])">Clear</button>
        </div>
        <p>Last 60 samples, one per second. Each chart scales to its own peak.</p>
        @for (metric of charts(); track metric.label) {
            <section>
                <div>
                    {{ metric.label }} <strong>{{ metric.current }}</strong>
                </div>
                <svg
                    viewBox="0 0 60 30"
                    preserveAspectRatio="none"
                    role="img"
                    [attr.aria-label]="metric.label + ', current ' + metric.current + ', peak ' + metric.peak"
                >
                    <path
                        [attr.d]="metric.path"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.5"
                        vector-effect="non-scaling-stroke"
                    />
                </svg>
                <small>Peak {{ metric.peak }}</small>
            </section>
        }
        <p>UI timing shows the 95th percentile of visible WebView frame intervals. Memory covers the native editor process. Gaps indicate unavailable measurements.</p>
    `,
    styles: [
        `
            div {
                display: flex;
                align-items: center;
                gap: 6px;
            }
            strong {
                margin-left: auto;
                font-variant-numeric: tabular-nums;
            }
            p,
            small {
                color: var(--color-text-secondary);
            }
            section {
                margin: 14px 0;
            }
            svg {
                display: block;
                width: 100%;
                height: 48px;
                margin: 5px 0;
                background: var(--color-input);
                color: var(--color-action);
            }
        `,
    ],
})
export class PerformancePanel {
    protected readonly paused = signal(false);
    protected readonly samples = signal<readonly Sample[]>([]);
    protected readonly charts = computed(() =>
        metrics.map(({label, unit, digits}, index) => {
            const values = this.samples().map((row) => row[index]);
            const valid = values.filter((v) => v !== null);
            const format = (v?: number | null) =>
                v == null
                    ? '—'
                    : (v.toLocaleString(undefined, {maximumFractionDigits: digits}) + ' ' + unit).trim();
            return {
                label,
                current: format(values.at(-1)),
                peak: format(valid.length ? Math.max(...valid) : null),
                path: graphPath(values),
            };
        }),
    );

    constructor() {
        const destroy = inject(DestroyRef);
        let frames: number[] = [];
        let last: number | null = null;
        let frame = 0;
        const reset = () => { last = null; frames = []; };
        const measure = (now: number) => {
            if (this.paused() || document.hidden) reset();
            else {
                if (last !== null && now > last && frames.length < 512) frames.push(now - last);
                last = now;
            }
            frame = requestAnimationFrame(measure);
        };
        if (typeof requestAnimationFrame === 'function') frame = requestAnimationFrame(measure);
        document.addEventListener('visibilitychange', reset);
        destroy.onDestroy(() => {
            if (frame) cancelAnimationFrame(frame);
            document.removeEventListener('visibilitychange', reset);
        });
        let pending = false;
        const sample = async () => {
            if (this.paused() || pending) return;
            pending = true;
            const p95 = framePercentile(frames);
            frames = [];
            const [view, bytes] = await Promise.all([
                invoke<import('../../../../core/editor/editor.models').ViewportStatus>(
                    'editor_viewport_status',
                ).catch(() => null),
                invoke<number | null>('editor_memory_bytes').catch(() => null),
            ]);
            pending = false;
            if (destroy.destroyed || this.paused()) return;
            const row = view?.visible
                ? [view.gpu_time_ms, view.draw_calls, view.triangles, view.instances]
                : [null, null, null, null];
            this.samples.update((samples) => [
                ...samples.slice(-59),
                [p95, ...row, bytes === null ? null : bytes / 1048576],
            ]);
        };
        void sample();
        const interval = setInterval(sample, 1000);
        destroy.onDestroy(() => clearInterval(interval));
    }
}
