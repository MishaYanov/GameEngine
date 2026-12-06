import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {form, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EnvironmentPreviewRequest} from '../../../../core/editor/environment-profiles.models';
import {SceneEditingService} from '../scene-editing.service';
import {environmentTick} from './environment-profile-draft';

@Component({
    selector: 'editor-environment-preview',
    host: {'[class.expanded-tool]': '!!scope() && expanded()'},
    imports: [FormField, EditorIcon],
    template: `
        @if (scope(); as context) {
            <details #panel (toggle)="expanded.set(panel.open)">
                <summary title="Environment Preview" aria-label="Environment Preview"><editor-icon name="eye"/><span>Environment Preview @if (shown() !== null) { · Tick {{ shown() }} }</span></summary>
                <div class="controls">
                    <label>Preview phase (ticks)
                        <input inputmode="numeric" [formField]="fields.phase" [attr.aria-describedby]="phaseHintId"/>
                    </label>
                    <button type="button" [disabled]="blocked() || pending() || phase() === null"
                            (click)="preview()">Preview Environment</button>
                    <button type="button" [disabled]="blocked() || pending() || shown() === null"
                            (click)="restore()">Restore Authored Environment</button>
                </div>
                <small [id]="phaseHintId">{{ context.profile.id }} · 0 to {{ context.profile.duration_ticks - 1 }} ticks</small>
                @if (shown() !== null) { <p role="status">Preview paused at tick {{ shown() }}.</p> }
                @if (error(); as message) { <p role="alert">{{ message }}</p> }
            </details>
        }
    `,
    styles: [`
        :host {display: block; min-width: 0}
        :host(:empty) {display: none}
        details {padding: var(--space-1) var(--space-2)}
        summary {cursor: var(--cursor-action)}
        summary {display:flex; align-items:center; gap:6px; min-height:30px}
        @container landscape (max-width:48px) {summary span {display:none}}
        .controls {display: flex; align-items: end; flex-wrap: wrap; gap: var(--space-2); margin-block: var(--space-1)}
        label {display: grid; gap: var(--space-1)}
        input {width: 9rem; max-width: 100%; box-sizing: border-box}
        p {margin: var(--space-1) 0 0}
    `],
})
export class EnvironmentPreview {
    protected readonly expanded = signal(false);
    readonly blocked = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    private readonly profile = computed(() => {
        const snapshot = this.editor.snapshot();
        if (!snapshot || this.editor.capabilities()?.environment_profiles !== true) return null;
        const {project, active_scene_id: scene} = snapshot;
        const owner = project.world_regions?.find(region => region.scene === scene)?.world ?? scene;
        return project.environment?.profiles?.find(profile => profile.members.some(member => member.scene_id === owner)) ?? null;
    });
    protected readonly scope = computed(() => {
        const snapshot = this.editor.snapshot();
        const profile = this.profile();
        return snapshot?.mode === 'edit' && !snapshot.transaction && profile ? {
            scene: snapshot.active_scene_id, revision: snapshot.revision, generation: this.editor.workspaceGeneration(), profile,
        } : null;
    }, {equal: (a, b) => a?.scene === b?.scene && a?.revision === b?.revision && a?.generation === b?.generation &&
        a?.profile.id === b?.profile.id});
    private readonly draft = linkedSignal({source: () => {
        const scope = this.scope();
        return scope ? JSON.stringify([scope.generation, scope.scene, scope.profile.id, scope.profile.duration_ticks, scope.profile.start_phase_ticks]) : '';
    }, computation: () => ({phase: String(this.scope()?.profile.start_phase_ticks ?? 0)})});
    protected readonly fields = form(this.draft);
    protected readonly phaseHintId = `environment-preview-phase-${crypto.randomUUID()}`;
    protected readonly phase = computed(() => {
        const scope = this.scope();
        return scope ? environmentTick(this.draft().phase, scope.profile.duration_ticks - 1) : null;
    });
    protected readonly pending = linkedSignal({source: this.scope, computation: () => false});
    protected readonly shown = linkedSignal({source: this.scope, computation: (): number | null => null});
    protected readonly error = linkedSignal({source: this.scope, computation: (): string | null => null});
    private submitted: {request: EnvironmentPreviewRequest; generation: number} | null = null;

    constructor() {
        this.destroy.onDestroy(() => {
            const context = this.scope();
            const active = this.submitted;
            if (context && active?.generation === context.generation && active.request.scene_id === context.scene &&
                active.request.expected_revision === context.revision) {
                void this.editor.previewEnvironment({...active.request, phase_ticks: null}, active.generation).catch(() => undefined);
            }
        });
    }

    protected async preview(): Promise<void> {
        const phase = this.phase();
        if (phase !== null) await this.present(phase);
    }

    protected async restore(): Promise<void> {
        if (this.shown() !== null) await this.present(null);
    }

    private async present(phase: number | null): Promise<void> {
        const context = this.scope();
        if (!context || this.blocked() || this.pending()) return;
        this.pending.set(true);
        this.error.set(null);
        const current = () => !this.destroy.destroyed && this.scope() === context;
        const show = async () => {
            const scope = await this.editor.authoringScope(context.generation);
            if (!current()) return;
            if (scope.revision !== context.revision) throw new Error('The scene changed. Choose a preview phase again.');
            const request = {scene_id: context.scene, expected_generation: scope.nativeGeneration,
                expected_revision: scope.revision, phase_ticks: phase};
            this.submitted = {request, generation: context.generation};
            const result = await this.editor.previewEnvironment(request, context.generation);
            if (!current()) return;
            if (result && result.profile_id !== context.profile.id) throw new Error('The editor returned a different environment profile.');
            this.shown.set(result?.phase_ticks ?? null);
            if (!result) this.submitted = null;
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(show);
                if (!accepted && current()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await show();
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.pending.set(false);
        }
    }
}
