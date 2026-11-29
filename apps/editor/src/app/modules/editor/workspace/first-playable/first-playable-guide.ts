import {Component, computed, inject, output} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';

@Component({
    selector: 'editor-first-playable',
    template: `
        @if (targets(); as scene) {
            <details class="first-playable">
                <summary>First Playable guide</summary>
                <ol>
                    <li>Press Play. Walk into the Bronze Key and cross the gate when it turns green.</li>
                    <li>
                        Stop Play and change an object or ask how its behavior works.
                        <div class="actions">
                            <button type="button" [disabled]="playing()" (click)="inspectRequested.emit(scene.gate)">Inspect Gate</button>
                            <button type="button" [disabled]="playing()" (click)="askRequested.emit(scene.key)">Ask Agent About the Key</button>
                        </div>
                    </li>
                    <li>Open the UI tab to edit the play prompt. Play again, then choose Export Game.</li>
                </ol>
            </details>
        }
    `,
    styles: `
        :host { display: block; }
        .first-playable { margin: var(--space-1) var(--space-2); }
        ol { margin-block: var(--space-2); padding-inline-start: var(--space-4); }
        li + li { margin-block-start: var(--space-2); }
        .actions { display: flex; flex-wrap: wrap; gap: var(--space-2); margin-block-start: var(--space-1); }
    `,
})
export class FirstPlayableGuide {
    private readonly editor = inject(EditorService);
    readonly inspectRequested = output<string>();
    readonly askRequested = output<string>();
    protected readonly playing = computed(() => this.editor.snapshot()?.mode === 'play');
    protected readonly targets = computed(() => {
        const document = this.editor.snapshot()?.document;
        if (!document) return null;
        const names = document.bindings;
        const gate = names['first_playable_gate'];
        const key = names['first_playable_key'];
        if (!gate || !key || !names['first_playable_player']) return null;
        return document.entities.some(entity => entity.key === gate) && document.entities.some(entity => entity.key === key)
            ? {gate, key} : null;
    });
}
