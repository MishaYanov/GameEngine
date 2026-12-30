import {Component, computed, effect, inject, input, signal, untracked} from '@angular/core';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import type {GameplayInspection} from '../../../../core/editor/gameplay-inspection';

@Component({
    selector: 'editor-gameplay-monitor',
    template: `
        <section aria-label="Project gameplay">
            <h3>Project gameplay</h3>
            @if (error(); as message) {
                <p role="alert">{{ message }}</p>
            } @else if (inspection(); as data) {
                <p role="status">{{ labels[data.reload_state] }} · Reloads {{ data.reload_count }}</p>
                @if (data.reload_error) {
                    <pre role="alert">{{ data.reload_error }}</pre>
                }
                @if (data.budget; as fuel) {
                    <p>Script budget · {{ percent(fuel) }}% of {{ fuel[1] }} fuel</p>
                }
                @if (data.time_scale) {
                    <p>{{ data.controls_captured ? 'Overlay controls' : 'Game controls' }} · {{ data.time_scale }}×</p>
                }
                @if (variables().length) {
                    <dl aria-label="Typed variables">
                        @for (row of variables(); track row[0]) {
                            <dt>{{ row[0] }}</dt><dd>{{ row[1] }}</dd>
                        }
                    </dl>
                }
                <dl aria-label="Live gameplay values">
                    @for (row of rows(); track row[0]) {
                        <dt>{{ row[0] }}</dt><dd>{{ row[1] }}</dd>
                    }
                </dl>
                @if (runtimeRows().length) {
                    <p>Run only</p>
                    <dl aria-label="Runtime values">
                        @for (row of runtimeRows(); track row[0]) {
                            <dt>{{ row[0] }}</dt><dd>{{ row[1] }}</dd>
                        }
                    </dl>
                }
                @if (data.recent_events?.length) {
                    <p>Recent events · newest first</p>
                    <dl aria-label="Recent gameplay events">
                        @for (event of data.recent_events; track $index) {
                            <dt>{{ event.name }} ({{ event.position.join(', ') }})</dt><dd>{{ event.value }}</dd>
                        }
                    </dl>
                }
                @if (!rows().length && !runtimeRows().length && !variables().length) { <p>No values committed yet.</p> }
            } @else { <p>Reading gameplay values…</p> }
        </section>
    `,
    styles: `
        section {padding-block: var(--space-2); border-block: 1px solid var(--color-border-strong)}
        h3, p, dl, dd {margin: 0}
        p, dl {margin-block-start: var(--space-2)}
        dl {display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--space-1);
            max-height: 14rem; overflow: auto; font-family: monospace}
        dt {overflow-wrap: anywhere}
        dd {max-width: 15rem; overflow-wrap: anywhere; font-variant-numeric: tabular-nums; text-align: end}
        pre {white-space: pre-wrap; overflow-wrap: anywhere; max-height: 10rem; overflow: auto}
    `,
})
export class GameplayMonitor {
    readonly runId = input.required<string>();
    private readonly editor = inject(EditorService);
    protected readonly variables = computed(() => Object.entries(this.inspection()?.variables ?? {}));
    protected percent([used, limit]: readonly [number, number]): string {
        return (used * 100 / limit).toFixed(1);
    }
    protected readonly runtimeRows = computed(() => Object.entries(this.inspection()?.runtime ?? {}));
    protected readonly inspection = signal<GameplayInspection | null>(null);
    protected readonly error = signal('');
    protected readonly rows = computed(() => Object.entries(this.inspection()?.values ?? {}));
    protected readonly labels = {
        idle: 'Running', compiling: 'Compiling changes…', applied: 'Changes applied', error: 'Reload failed',
    };

    constructor() {
        effect(cleanup => {
            const generation = this.editor.workspaceGeneration();
            const run = this.runId();
            let stopped = false;
            let timer: ReturnType<typeof setTimeout> | undefined;
            this.inspection.set(null);
            this.error.set('');
            const current = () => !stopped && generation === this.editor.workspaceGeneration() && run === this.runId();
            let context: WorkspaceAssetScope | undefined;
            const poll = async () => {
                try {
                    // The command queue's busy signal must not restart this effect.
                    context ??= await untracked(() => this.editor.authoringScope(generation));
                    if (!current()) return;
                    const data = await this.editor.inspectGameplay(context);
                    if (!current()) return;
                    this.inspection.set(data.active && data.run_id === run ? data : null);
                    this.error.set('');
                } catch (error) {
                    if (!current()) return;
                    this.inspection.set(null);
                    this.error.set(error instanceof Error ? error.message : String(error));
                }
                if (current()) timer = setTimeout(poll, 400);
            };
            void poll();
            cleanup(() => {
                stopped = true;
                clearTimeout(timer);
            });
        });
    }
}
