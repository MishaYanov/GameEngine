import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, signal, untracked} from '@angular/core';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import type {PlaytestComparison, PlaytestRouteSummary, PlaytestStatus} from '../../../../core/editor/playtest.models';
import {SceneEditingService} from '../scene-editing.service';
import {WorkspaceDraftReview} from '../workspace-draft-review';
import {PlaytestRoute, playtestSeconds} from './playtest-route';
import {GameplayChecks} from './gameplay-checks';

type Action = 'arm' | 'export' | 'replay' | 'compare' | 'cancel';
type StatusScope = Pick<WorkspaceAssetScope, 'nativeGeneration' | 'workspaceGeneration'>;
interface StatusRequest { readonly generation: number; readonly task: Promise<void> }
const statusLabels: Readonly<Record<PlaytestStatus['recording'], string>> = {
    idle: '', armed: 'Recording is armed. Press Play to begin.', recording: 'Recording gameplay input and route.',
    limit_reached: 'Recording limit reached. The recorded portion is ready to export.', ready: 'Recording is ready to export.',
    interrupted: 'Recording was interrupted.',
};

@Component({
    selector: 'editor-playtest-tools',
    imports: [PlaytestRoute, GameplayChecks],
    templateUrl: './playtest-tools.html',
    styleUrl: './playtest-tools.scss',
})
export class PlaytestTools {
    readonly blocked = input(false);
    readonly visible = input(true);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly drafts = inject(WorkspaceDraftReview, {optional: true});
    private readonly destroy = inject(DestroyRef);
    protected readonly supported = computed(() => this.editor.nativeAvailable && this.editor.capabilities()?.playtest_traces === true &&
        !!this.editor.snapshot());
    private readonly generation = this.editor.workspaceGeneration;
    private readonly revision = computed(() => this.editor.snapshot()?.revision);
    protected readonly expanded = linkedSignal({source: this.generation, computation: () => false});
    protected readonly status = linkedSignal({source: this.generation, computation: (): PlaytestStatus | null => null});
    protected readonly message = linkedSignal({source: this.generation, computation: (): string | null => null});
    protected readonly error = linkedSignal({source: this.generation, computation: (): string | null => null});
    protected readonly exported = linkedSignal({source: this.generation, computation: (): PlaytestRouteSummary | null => null});
    protected readonly comparison = linkedSignal({source: this.generation, computation: (): PlaytestComparison | null => null});
    private readonly action = linkedSignal({source: this.generation, computation: (): Action | null => null});
    protected readonly pending = computed(() => this.action() !== null);
    protected readonly live = this.editor.playing;
    protected readonly seconds = playtestSeconds;
    private scope: StatusScope | null = null;
    private statusRequest: StatusRequest | null = null;

    protected readonly available = computed(() => this.supported() && this.visible() && !this.blocked() &&
        !this.pending() && !this.editor.busy());
    protected readonly idle = computed(() => this.status()?.recording === 'idle' && !this.status()?.replaying);
    protected readonly needsSave = computed(() => this.editor.dirty() || this.editing?.hasChanges() === true);
    protected readonly canStart = computed(() => this.available() && this.idle() && !this.live() &&
        !this.needsSave() && this.editor.snapshot()?.transaction == null && this.editing?.ready() !== false);
    protected readonly canExport = computed(() => {
        const recording = this.status()?.recording;
        return this.available() && (recording === 'recording' || recording === 'ready' || recording === 'limit_reached');
    });
    protected readonly canCancel = computed(() => this.available() && this.status() !== null && !this.idle());
    protected readonly hint = computed(() => {
        const status = this.status();
        if (status?.replaying) return 'Replaying recorded gameplay.';
        return status ? statusLabels[status.recording] : '';
    });
    protected readonly lastResult = computed(() => this.exported() ?? this.status()?.result ?? null);

    constructor() {
        effect(onCleanup => {
            const generation = this.generation();
            if (!this.supported()) return;
            untracked(() => void this.refresh(generation, true));
            const timer = setInterval(() => {
                const status = this.status();
                if (this.expanded() || status?.replaying || status?.recording === 'armed' || status?.recording === 'recording') {
                    void this.refresh(generation);
                }
            }, 600);
            onCleanup(() => clearInterval(timer));
        });
        effect(() => {
            const revision = this.revision();
            if (revision === undefined || !this.supported()) return;
            untracked(() => {
                if (this.scope && (this.expanded() || this.status()?.recording !== 'idle' || this.status()?.replaying)) {
                    void this.refresh(this.generation());
                }
            });
        });
    }

    protected toggle(open: boolean): void {
        this.expanded.set(open);
        if (open && !this.status()) void this.refresh(this.generation(), true);
    }

    protected async arm(): Promise<void> {
        if (!this.canStart()) return;
        await this.run('arm', scope => this.editor.armPlaytest(scope), true);
    }

    protected async exportTrace(): Promise<void> {
        if (!this.canExport()) return;
        await this.run('export', async scope => {
            const result = await this.editor.exportPlaytest(scope);
            if (result && this.current(scope.workspaceGeneration)) {
                this.exported.set(result);
                this.message.set('Playtest exported.');
            }
        });
    }

    protected async replay(): Promise<void> {
        if (!this.canStart()) return;
        const target = this.drafts?.capture();
        const open = () => this.run('replay', async scope => {
            if (await this.editor.openPlaytestReplay(scope) && this.current(scope.workspaceGeneration)) {
                this.exported.set(null);
            }
        }, true);
        if (target && this.drafts) await this.drafts.run(target, open);
        else await open();
    }

    protected async compare(): Promise<void> {
        if (!this.available() || this.live()) return;
        await this.run('compare', async scope => {
            const result = await this.editor.comparePlaytests(scope);
            if (result && this.current(scope.workspaceGeneration)) this.comparison.set(result);
        });
    }

    protected async cancel(): Promise<void> {
        if (!this.canCancel()) return;
        await this.run('cancel', async scope => {
            await this.editor.cancelPlaytest(scope);
            if (this.current(scope.workspaceGeneration)) this.message.set('Playtest canceled.');
        });
    }

    private async run(action: Action, perform: (scope: WorkspaceAssetScope) => Promise<void>, commitEdit = false): Promise<void> {
        if (!this.available()) return;
        const generation = this.generation();
        const sceneId = this.editor.snapshot()?.active_scene_id;
        this.statusRequest = null;
        this.action.set(action);
        this.error.set(null);
        this.message.set(null);
        const invoke = async () => {
            if (!this.current(generation) || (commitEdit && this.editor.snapshot()?.active_scene_id !== sceneId)) return;
            const scope = await this.editor.authoringScope(generation);
            const snapshot = this.editor.snapshot();
            if (!this.current(generation)) return;
            if (commitEdit && (snapshot?.active_scene_id !== sceneId || snapshot?.mode !== 'edit' || scope.revision !== snapshot.revision)) {
                throw new Error('The scene changed. Review it before starting a playtest.');
            }
            this.scope = scope;
            await perform(scope);
        };
        try {
            if (commitEdit && this.editing) {
                const accepted = await this.editing.withCommittedEdit(invoke);
                if (!accepted && this.current(generation)) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await invoke();
        } catch (error) {
            if (this.current(generation)) this.error.set(errorMessage(error));
        } finally {
            if (this.current(generation)) {
                this.action.set(null);
                await this.refresh(generation);
            }
        }
    }

    private refresh(generation: number, initialize = false): Promise<void> {
        if (!this.current(generation) || this.pending()) return Promise.resolve();
        if (this.statusRequest?.generation === generation) return this.statusRequest.task;
        const task: Promise<void> = Promise.resolve().then(() => this.readStatus(generation,
            () => this.statusRequest?.task === task, initialize));
        this.statusRequest = {generation, task};
        return task;
    }

    private async readStatus(generation: number, ownsRequest: () => boolean, initialize: boolean): Promise<void> {
        const current = () => this.current(generation) && ownsRequest();
        try {
            let scope = this.scope;
            if (scope?.workspaceGeneration !== generation) {
                scope = await this.editor.authoringScope(generation);
                if (!current()) return;
                this.scope = scope;
            }
            const status = await this.editor.playtestStatus(scope);
            if (current() && !this.pending()) {
                this.status.set(status);
                if (status.result) this.exported.set(null);
            }
        } catch (error) {
            if (current() && (initialize || !this.status())) this.error.set(errorMessage(error));
        } finally {
            if (ownsRequest()) this.statusRequest = null;
        }
    }

    private current(generation: number): boolean {
        return !this.destroy.destroyed && this.generation() === generation && this.supported();
    }
}

function errorMessage(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
}
