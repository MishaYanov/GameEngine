import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, output, signal, untracked} from '@angular/core';
import {form} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {
    type ProbeGridBakeResult, type ProbeGridBakeScope, type ProbeGridLayout, probeSampleCount,
} from '../../../../core/editor/probe-grid.models';
import {SceneEditingService} from '../scene-editing.service';
import {probeGridDraft, probeGridLayout} from './probe-grid-draft';
import {ProbeGridFields} from './probe-grid-fields';

interface SceneScope {
    readonly generation: number;
    readonly scene: string;
}

interface ProbeRun {
    readonly id: string;
    readonly scope: SceneScope;
    readonly revision: number;
    readonly request?: ProbeGridBakeScope;
}

type BakeOutcome = {readonly result: ProbeGridBakeResult} | {readonly error: unknown};

@Component({
    selector: 'editor-scene-probe-baker',
    imports: [ProbeGridFields],
    template: `
        <details>
            <summary>Bake a probe grid</summary>
            <fieldset [disabled]="!editable() || baking() || canceling()">
                <legend>Probe bake settings</legend>
                <editor-probe-grid-fields [fields]="fields"/>
                @if (sampleCount(); as count) { <p>{{ count }} probes</p> }
                @if (candidate().error; as error) { <small role="status">{{ error }}</small> }
            </fieldset>
            <div class="actions">
                <button type="button" [disabled]="!canBake()" (click)="bake()">Bake Probe Grid</button>
                <button type="button" [disabled]="!baking() || canceling()" (click)="cancel()">Cancel Probe Bake</button>
            </div>
        </details>
        @if (message(); as feedback) { <p role="status">{{ feedback }}</p> }
        @if (error(); as failure) { <p role="alert">{{ failure }}</p> }
    `,
    styles: [`
        :host {display: grid; gap: var(--space-2)}
        .actions {display: flex; flex-wrap: wrap; gap: var(--space-2); margin-block-start: var(--space-2)}
        fieldset {display: grid; gap: var(--space-2); min-width: 0; margin: var(--space-2) 0 0}
        p {margin: 0}
    `],
})
export class SceneProbeBaker {
    readonly editable = input(false);
    readonly baked = output<ProbeGridBakeResult>();

    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    private readonly scope = computed<SceneScope | null>(() => {
        const scene = this.editor.snapshot()?.active_scene_id;
        return scene == null ? null : {generation: this.editor.workspaceGeneration(), scene};
    }, {equal: (a, b) => a?.generation === b?.generation && a?.scene === b?.scene});
    private readonly draft = linkedSignal({source: this.scope, computation: probeGridDraft});
    private readonly active = signal<ProbeRun | null>(null);
    private readonly cancellation = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly fields = form(this.draft);
    protected readonly message = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly error = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly baking = computed(() => this.active() !== null);
    protected readonly canceling = computed(() => this.cancellation() !== null);
    protected readonly candidate = computed((): {layout: ProbeGridLayout | null; error: string | null} => {
        try {
            return {layout: probeGridLayout(this.draft()), error: null};
        } catch (error) {
            return {layout: null, error: messageOf(error)};
        }
    });
    protected readonly sampleCount = computed(() => {
        const layout = this.candidate().layout;
        return layout ? probeSampleCount(layout) : null;
    });
    protected readonly canBake = computed(() => {
        const snapshot = this.editor.snapshot();
        return this.editable() && snapshot?.mode === 'edit' && !snapshot.transaction &&
            this.active() === null && !this.canceling() && this.candidate().layout !== null;
    });

    constructor() {
        effect(() => {
            const run = this.active();
            if (!run || this.current(run)) return;
            untracked(() => {
                this.active.set(null);
                if (run.scope === this.scope()) this.message.set('Probe bake ended because the scene changed.');
                void this.cancelRequest(run).catch(() => undefined);
            });
        });
        this.destroy.onDestroy(() => {
            const run = this.active();
            if (run) void this.cancelRequest(run).catch(() => undefined);
        });
    }

    protected async bake(): Promise<void> {
        const scope = this.scope();
        const snapshot = this.editor.snapshot();
        const layout = this.candidate().layout;
        if (!scope || !snapshot || !layout || !this.canBake()) return;
        const run: ProbeRun = {id: crypto.randomUUID(), scope, revision: snapshot.revision};
        this.active.set(run);
        this.message.set('Baking probe grid…');
        this.error.set(null);
        let outcome: Promise<BakeOutcome> | undefined;
        const launch = async () => {
            const native = await this.editor.authoringScope(scope.generation);
            if (!this.current(run)) return;
            if (native.revision !== run.revision) throw new Error('The scene changed. Review the probe bounds and bake again.');
            const request = {scene_id: scope.scene, expected_generation: native.nativeGeneration,
                expected_revision: native.revision, request_id: run.id};
            this.active.set({...run, request});
            outcome = this.editor.bakeProbeGrid({...request, ...layout}, scope.generation).then(
                result => ({result}), (error: unknown) => ({error}));
        };
        try {
            if (this.editing) {
                const available = await this.editing.withCommittedEdit(launch);
                if (!available && this.current(run)) throw new Error(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else {
                await launch();
            }
            if (!outcome || !this.current(run)) return;
            const reply = await outcome;
            if (!this.current(run)) return;
            if ('error' in reply) throw reply.error;
            this.baked.emit(reply.result);
            this.message.set(`Baked ${reply.result.samples} probes. Apply Lighting to use the grid.`);
        } catch (error) {
            if (this.current(run)) {
                this.message.set(null);
                this.error.set(messageOf(error));
            }
        } finally {
            if (!this.destroy.destroyed && this.active()?.id === run.id) {
                this.active.set(null);
                if (run.scope === this.scope() && this.editor.snapshot()?.revision !== run.revision) {
                    this.message.set('Probe bake ended because the scene changed.');
                }
            }
        }
    }

    protected async cancel(): Promise<void> {
        const run = this.active();
        if (!run || this.canceling()) return;
        this.active.set(null);
        this.cancellation.set(run.id);
        this.message.set('Canceling probe bake…');
        this.error.set(null);
        const current = () => !this.destroy.destroyed && this.cancellation() === run.id && run.scope === this.scope();
        try {
            const canceled = await this.cancelRequest(run);
            if (current()) this.message.set(canceled ? 'Probe bake canceled.' : 'The bake result was discarded.');
        } catch (error) {
            if (current()) {
                this.message.set(null);
                this.error.set(messageOf(error));
            }
        } finally {
            if (current()) this.cancellation.set(null);
        }
    }

    private current(run: ProbeRun): boolean {
        const snapshot = this.editor.snapshot();
        return !this.destroy.destroyed && run.scope === this.scope() && this.active()?.id === run.id &&
            snapshot?.mode === 'edit' && !snapshot.transaction && snapshot.revision === run.revision;
    }

    private cancelRequest(run: ProbeRun): Promise<boolean> {
        return run.request ? this.editor.cancelProbeGrid(run.request, run.scope.generation) : Promise.resolve(true);
    }
}

function messageOf(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
}
