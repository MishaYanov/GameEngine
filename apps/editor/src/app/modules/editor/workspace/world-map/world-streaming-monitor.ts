import {Component, computed, input, output} from '@angular/core';
import type {SceneId} from '../../../../core/editor/editor.models';
import type {WorldRegionRetryRequest, WorldStreamingStatus} from '../../../../core/editor/viewport-editor.models';
import {formatResidencyBytes, type RegionResidencyBudget} from '../../../../core/editor/world-residency.models';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

const budgetLabels: Readonly<Record<RegionResidencyBudget['kind'], string>> = {
    cells: 'Resident cells', cpu_bytes: 'Retained CPU source', gpu_bytes: 'Logical GPU assets',
};

@Component({
    selector: 'editor-world-streaming-monitor',
    imports: [EditorIcon],
    template: `
        <aside aria-label="World streaming">
            <div class="stats">
                <strong>{{ streaming().residency_usage?.resident_cells ?? residentCount() }} loaded</strong>
                @if (streaming().residency_usage; as usage) {
                    <span>{{ bytes(usage.retained_cpu_bytes) }} retained CPU source</span>
                    <span>{{ bytes(usage.live_gpu_bytes) }} logical GPU assets</span>
                } @else if (assetBytes() !== null) { <span>{{ (assetBytes()! / 1048576).toFixed(1) }} MiB scene assets</span> }
                @if (gpuTime() !== null) { <span>{{ gpuTime()!.toFixed(1) }} ms GPU frame</span> }
            </div>
            @if (streaming().waiting_at; as cell) {
                <p role="status">Waiting at the {{ cell }} boundary</p>
            }
            @if (streaming().baseline_budget; as budget) {
                <p class="failure" role="status">Persistent world exceeds its {{ budgetLabel[budget.kind] }} budget ·
                    using {{ budgetAmount(budget.kind, budget.required) }} · limit {{ budgetAmount(budget.kind, budget.limit) }}</p>
            }
            @if (streaming().budget_block; as block) {
                <div class="failure">
                    <p role="status"><strong>{{ block.scene_id }}</strong> · {{ budgetLabel[block.budget.kind] }} budget ·
                        needs {{ budgetAmount(block.budget.kind, block.budget.required) }} · limit {{ budgetAmount(block.budget.kind, block.budget.limit) }}</p>
                    <p>The engine checks again as residency changes.</p>
                </div>
            }
            @for (failure of failures(); track failure.scene_id) {
                <div class="failure">
                    <p role="alert"><strong>{{ failure.scene_id }}</strong> · {{ failure.error || 'The cell could not load.' }}</p>
                    <button type="button" (click)="retry(failure.scene_id)" [disabled]="retrying()">
                        <editor-icon name="refresh"/> Retry {{ failure.scene_id }}
                    </button>
                </div>
            }
            @if (error(); as message) { <p class="failure" role="alert">{{ message }}</p> }
            @if (rows().length) {
                <details><summary>Region events</summary>
                    <ul aria-label="Recent region events">
                        @for (row of rows(); track $index) {
                            <li><time>{{ (row.event.elapsed_ms / 1000).toFixed(2) }} s</time>
                                <span>{{ row.event.scene_id }} · {{ row.label }}</span></li>
                        }
                    </ul>
                </details>
            }
        </aside>
    `,
    styles: `
        :host { display: block; min-inline-size: 0; }
        aside { padding: var(--space-2); border-top: 1px solid var(--color-border); font-size: var(--font-size-xs); }
        .stats { display: flex; flex-wrap: wrap; gap: var(--space-2); color: var(--color-text-secondary); }
        p, details { margin: var(--space-2) 0 0; }
        .failure { overflow-wrap: anywhere; color: var(--color-danger); }
        ul { max-block-size: 6rem; overflow: auto; list-style: none; padding: 0; }
        li { display: flex; gap: var(--space-2); padding-block: var(--space-1); }
        time { font-variant-numeric: tabular-nums; white-space: nowrap; color: var(--color-text-secondary); }
        button {
            display: inline-flex;
            align-items: center;
            gap: var(--space-1);
            min-block-size: 1.625rem;
            padding: var(--space-1) var(--space-2);
            margin-top: var(--space-1);
            border: 1px solid var(--color-border);
            border-radius: var(--radius-sm);
            color: var(--color-text);
            background: var(--color-control);
            font: inherit;
        }
        button:not(:disabled):hover { background: var(--color-control-hover); }
        button:focus-visible { outline: 2px solid var(--color-action); }
    `,
})
export class WorldStreamingMonitor {
    readonly streaming = input.required<WorldStreamingStatus>();
    readonly residentCount = input(0);
    readonly assetBytes = input<number | null>(null);
    readonly gpuTime = input<number | null>(null);
    readonly retrying = input(false);
    readonly error = input<string | null>(null);
    readonly retryRequested = output<WorldRegionRetryRequest>();
    protected readonly bytes = formatResidencyBytes;
    protected readonly budgetLabel = budgetLabels;

    protected readonly failures = computed(() => {
        const blocked = this.streaming().budget_block?.scene_id;
        const latest = new Map(this.streaming().events.map(event => [event.scene_id, event]));
        return [...latest.values()].filter(event => event.phase === 'failed' && event.scene_id !== blocked);
    });
    protected readonly rows = computed(() => {
        const starts = new Map<SceneId, number>();
        return this.streaming().events.map(event => {
            if (event.phase === 'loading') starts.set(event.scene_id, event.elapsed_ms);
            const started = starts.get(event.scene_id);
            if (['loaded', 'failed', 'unloaded'].includes(event.phase)) starts.delete(event.scene_id);
            const label = event.phase[0].toUpperCase() + event.phase.slice(1);
            return {
                event, label: event.phase === 'loaded' && started !== undefined
                    ? label + ' in ' + Math.max(0, event.elapsed_ms - started) + ' ms' : label
            };
        }).slice(-20).reverse();
    });

    protected retry(sceneId: SceneId): void {
        if (!this.retrying() && this.failures().some(event => event.scene_id === sceneId)) {
            this.retryRequested.emit({run_id: this.streaming().run_id, scene_id: sceneId});
        }
    }

    protected budgetAmount(kind: RegionResidencyBudget['kind'], value: number): string {
        return kind === 'cells' ? `${value} cells` : this.bytes(value);
    }
}
