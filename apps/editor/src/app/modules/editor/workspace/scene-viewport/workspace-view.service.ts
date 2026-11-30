import {computed, effect, inject, Injectable, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ViewportView} from '../../../../core/editor/viewport-editor.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import type {WorkspaceViewKind} from '../../../../core/editor/workspace/workspace-view';
import {type WorkspaceLocation, WorkspaceNavigation} from '../workspace-navigation';

interface AuthoringAvailability {
    readonly prop: () => boolean;
    readonly ui?: () => boolean;
    readonly animator: () => boolean;
    readonly controlsGraph: () => boolean;
    readonly audio?: () => boolean;
    readonly behavior?: () => boolean;
}

const PRIMARY_VIEWS = ['scene-viewport', 'game-preview'] as const;

/** Coordinates workspace tabs with the native viewport and the current play run. */
@Injectable()
export class WorkspaceViewService {
    readonly gameView = computed(() => this.activeViewKind() === 'game-preview');
    readonly worldView = computed(() => this.activeViewKind() === 'world-map');
    readonly uiView = computed(() => this.activeViewKind() === 'ui-workspace');
    readonly behaviorView = computed(() => this.activeViewKind() === 'behavior-workspace');
    readonly audioView = computed(() => this.activeViewKind() === 'audio-workspace');
    private readonly audioOriginState = signal<'scene' | 'prop'>('scene');
    readonly audioOrigin = this.audioOriginState.asReadonly();
    readonly propView = computed(() => this.activeViewKind() === 'prop-workspace');
    readonly controlsGraphView = computed(() => this.activeViewKind() === 'controls-graph');
    readonly animatorView = computed(() => this.activeViewKind() === 'animation-controller');
    readonly animationView = computed(() => this.activeViewKind() === 'animation-workspace');
    private readonly animationScope = signal<'scene' | 'prop'>('scene');
    readonly animationOrigin = this.animationScope.asReadonly();
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly navigation = inject(WorkspaceNavigation, {optional: true});
    readonly gameStatus = this.viewport.gameStatus;
    readonly restartAvailable = computed(() =>
        this.gameView() && this.gameStatus() !== null && this.editor.viewport()?.attached === true &&
        !this.editor.busy() && this.viewport.pending() === 0
    );
    readonly gameKeyboardCaptured = computed(() => {
        const state = this.viewport.state();
        return state?.settings.view === 'game' && state.focused;
    });
    private readonly authoringAvailability = signal<AuthoringAvailability | null>(null);
    readonly availableViews = computed<readonly WorkspaceViewKind[]>(() => {
        const snapshot = this.editor.snapshot();
        if (!snapshot) return PRIMARY_VIEWS;
        const views: WorkspaceViewKind[] = [...PRIMARY_VIEWS];
        if (!this.editor.playing() || snapshot.project?.world_regions?.length) views.push('world-map');
        if (this.editor.playing()) return views;
        const authoring = this.authoringAvailability();
        if (authoring?.ui?.()) views.push('ui-workspace');
        if (authoring?.prop()) views.push('prop-workspace');
        views.push('animation-workspace');
        if (authoring?.animator()) views.push('animation-controller');
        if (authoring?.controlsGraph()) views.push('controls-graph');
        if (authoring?.audio?.()) views.push('audio-workspace');
        if (authoring?.behavior?.()) views.push('behavior-workspace');
        return views;
    });
    private readonly activeView = signal<WorkspaceViewKind>('scene-viewport');
    readonly activeViewKind = computed(() => {
        const selected = this.activeView();
        if (this.availableViews().includes(selected)) return selected;
        return this.editor.playing() ? 'game-preview' : 'scene-viewport';
    });
    private readonly restartFailure = signal<{ runId: string; generation: number; message: string } | null>(null);
    readonly gameError = computed(() => {
        const status = this.gameStatus();
        if (!status) return null;
        const failure = this.restartFailure();
        return failure?.runId === status.run_id && failure.generation === this.editor.workspaceGeneration()
            ? failure.message : this.viewport.state()?.error ?? null;
    });
    private requestedView: ViewportView | null = null;
    private returnFromPlay: WorkspaceViewKind = 'scene-viewport';
    private wasPlaying = false;

    constructor() {
        effect(() => {
            const playing = this.editor.playing();
            const available = this.availableViews();
            untracked(() => {
                const previous = this.activeView();
                if (playing && !this.wasPlaying) {
                    this.returnFromPlay = previous === 'game-preview' ? 'scene-viewport' : previous;
                    this.activeView.set('game-preview');
                } else {
                    const intended = this.wasPlaying && !playing ? this.returnFromPlay : previous;
                    this.activeView.set(available.includes(intended) ? intended : 'scene-viewport');
                }
                this.wasPlaying = playing;
            });
        });
        effect(() => {
            const state = this.viewport.state();
            if (!state || this.uiView() || this.propView() || this.animationView() || this.animatorView() || this.controlsGraphView() || this.audioView() || this.behaviorView()) return;
            if (this.worldView() && !this.editor.playing()) return;
            const view = this.gameView() || this.worldView() ? 'game' : 'scene';
            if (state.settings.view === view || this.requestedView === view) return;
            this.requestedView = view;
            void this.viewport.action({type: 'set_view', view}).catch(() => undefined).finally(() => {
                if (this.requestedView === view) this.requestedView = null;
            });
        });
    }

    setAuthoringAvailability(availability: AuthoringAvailability): void {
        this.authoringAvailability.set(availability);
    }

    selectView(kind: WorkspaceViewKind, origin?: 'scene' | 'prop', recordNavigation = true): void {
        if (!this.availableViews().includes(kind)) return;
        const from = this.navigationLocation();
        if (kind === 'audio-workspace' && origin !== undefined) this.audioOriginState.set(origin);
        if (kind === 'animation-workspace' && (origin !== undefined || !this.animationView())) {
            this.animationScope.set(origin ?? (this.propView() ? 'prop' : 'scene'));
        }
        this.activeView.set(kind);
        if (recordNavigation && !this.editor.playing() && this.editor.snapshot()) {
            this.navigation?.record(from, this.navigationLocation());
        }
    }

    setAnimationScope(origin: 'scene' | 'prop'): void {
        this.animationScope.set(origin);
    }

    navigationLocation(): Extract<WorkspaceLocation, { kind: 'view' }> {
        const view = this.activeViewKind();
        const origin = view === 'animation-workspace' ? this.animationOrigin()
            : view === 'audio-workspace' ? this.audioOrigin()
                : 'scene';
        return {kind: 'view', view, origin};
    }

    closePropView(): void {
        if (this.returnFromPlay === 'prop-workspace') this.returnFromPlay = 'scene-viewport';
        if (this.propView()) this.activeView.set('scene-viewport');
    }

    async restartRun(blocked: boolean): Promise<void> {
        const snapshot = this.editor.snapshot();
        const status = this.gameStatus();
        if (blocked || !snapshot || !status || !this.restartAvailable()) return;
        const generation = this.editor.workspaceGeneration();
        this.restartFailure.set(null);
        try {
            await this.viewport.action({
                type: 'restart_run', run_id: status.run_id, expected_revision: snapshot.revision,
            });
        } catch (error) {
            if (this.editor.workspaceGeneration() === generation && this.gameStatus()?.run_id === status.run_id) {
                this.restartFailure.set({
                    runId: status.run_id,
                    generation,
                    message: error instanceof Error ? error.message : String(error),
                });
            }
        }
    }
}
