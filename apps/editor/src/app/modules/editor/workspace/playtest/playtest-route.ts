import {Component, input} from '@angular/core';
import type {PlaytestRouteSummary} from '../../../../core/editor/playtest.models';

export function playtestSeconds(seconds: number, signed = false): string {
    const rounded = Math.round(seconds * 100) / 100;
    return `${signed && rounded > 0 ? '+' : ''}${rounded.toFixed(2)} s`;
}

@Component({
    selector: 'editor-playtest-route',
    template: `
        @let route = summary();
        @let identity = route.identity;
        <section [attr.aria-label]="label()">
            <h3>{{ label() }}</h3>
            @if (route.end === 'limit_reached') { <p>Recording limit reached. This result covers the recorded portion.</p> }
            <dl>
                <div><dt>Elapsed</dt><dd>{{ seconds(route.elapsed_ticks / identity.fixed_hz) }} · {{ route.elapsed_ticks }} ticks</dd></div>
                <div><dt>Estimated idle</dt><dd>{{ seconds(route.idle_ticks / identity.fixed_hz) }}</dd></div>
                <div><dt>Sampled time</dt><dd>{{ seconds(route.sampled_ticks / identity.fixed_hz) }} · {{ route.position_samples }} positions</dd></div>
                <div><dt>Entry scene</dt><dd>{{ identity.entry_scene_id }} · {{ identity.entry_scene_path }}</dd></div>
                <div><dt>Fixed rate</dt><dd>{{ identity.fixed_hz }} Hz</dd></div>
                <div><dt>Playable fingerprint</dt><dd><code>{{ identity.playable_fingerprint }}</code></dd></div>
            </dl>
            <details>
                <summary>Scenes visited ({{ route.scenes.length }})</summary>
                <ol>
                    @for (scene of route.scenes; track scene.scene_generation) { <li>{{ scene.scene_id }} · tick {{ scene.entry_tick }}</li> }
                </ol>
            </details>
            <details>
                <summary>Checkpoint order ({{ route.checkpoints.length }})</summary>
                @if (route.checkpoints.length) {
                    <ol>
                        @for (checkpoint of route.checkpoints; track $index) {
                            <li>{{ checkpoint.name }} · {{ checkpoint.scene_id }} · tick {{ checkpoint.tick }}</li>
                        }
                    </ol>
                } @else { <p>No checkpoints crossed.</p> }
            </details>
        </section>
    `,
    styles: [`
        :host {display: block; min-width: 0}
        section {display: grid; gap: var(--space-1)}
        h3, p, dl, dd, ol {margin: 0}
        h3 {font-size: var(--font-size-sm)}
        dl > div {display: grid; grid-template-columns: minmax(6rem, 9rem) minmax(0, 1fr); gap: var(--space-2)}
        dt {color: var(--color-text-secondary)}
        dd {overflow-wrap: anywhere}
        summary {cursor: var(--cursor-action)}
    `],
})
export class PlaytestRoute {
    readonly summary = input.required<PlaytestRouteSummary>();
    readonly label = input.required<string>();
    protected readonly seconds = playtestSeconds;
}
