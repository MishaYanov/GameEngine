import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {SceneId} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {BYTES_PER_MIB, WORLD_RESIDENCY_LIMITS, type WorldResidency, type WorldResidencyField} from '../../../../core/editor/world-residency.models';
import {SceneEditingService} from '../scene-editing.service';

const limits = [
    {key: 'max_resident_cells', label: 'Maximum resident cells', placeholder: '8'},
    {key: 'max_retained_cpu_bytes', label: 'Retained CPU source (bytes)', placeholder: '544 MiB'},
    {key: 'max_live_gpu_bytes', label: 'Logical GPU assets (bytes)', placeholder: '512 MiB'},
] as const satisfies readonly {key: WorldResidencyField; label: string; placeholder: string}[];

@Component({
    selector: 'editor-world-residency-budget',
    imports: [FormField],
    template: `
        <details>
            <summary>Residency budgets</summary>
            <fieldset [disabled]="!editable() || pending()">
                <legend>Budgets for {{ world() }}</legend>
                @for (limit of limits; track limit.key) {
                    <label>{{ limit.label }}
                        <input inputmode="numeric" [placeholder]="limit.placeholder" [formField]="fields[limit.key]"/>
                    </label>
                }
                <small>Leave a field blank to use the engine default. One MiB is {{ bytesPerMiB }} bytes.</small>
                @if (candidate().error; as message) { <p role="status">{{ message }}</p> }
                @if (error(); as message) { <p role="alert">{{ message }}</p> }
                <div class="actions">
                    <button type="button" [disabled]="!canApply()" (click)="apply()">Apply Residency Budgets</button>
                    <button type="button" [disabled]="!editable() || pending()" (click)="useDefaults()">Use Engine Defaults</button>
                </div>
            </fieldset>
        </details>
    `,
    styles: [`
        :host {display: block; min-width: 0; border-top: 1px solid var(--color-border); padding: var(--space-2)}
        summary {cursor: var(--cursor-action)}
        fieldset {display: grid; gap: var(--space-2); min-width: 0; margin: var(--space-2) 0 0}
        label {display: grid; gap: var(--space-1)}
        input {box-sizing: border-box; width: 100%}
        .actions {display: flex; flex-wrap: wrap; gap: var(--space-2)}
        p {margin: 0}
    `],
})
export class WorldResidencyBudget {
    readonly world = input.required<SceneId>();
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    protected readonly limits = limits;
    protected readonly bytesPerMiB = BYTES_PER_MIB.toLocaleString();
    private readonly baseline = computed(() => {
        const world = this.world();
        const snapshot = this.editor.snapshot();
        const value = snapshot?.project?.world_residency?.find(entry => entry.world === world) ?? null;
        return {generation: this.editor.workspaceGeneration(), activeScene: snapshot?.active_scene_id, world, value};
    }, {equal: (a, b) => a.generation === b.generation && a.activeScene === b.activeScene && a.world === b.world && equalBudget(a.value, b.value)});
    private readonly draft = linkedSignal(() => draftFrom(this.baseline().value));
    protected readonly fields = form(this.draft);
    protected readonly pending = signal(false);
    protected readonly error = linkedSignal({source: this.baseline, computation: (): string | null => null});
    protected readonly candidate = computed((): {value: WorldResidency | null; error: string | null} => {
        const draft = this.draft();
        const values: Partial<Record<WorldResidencyField, number>> = {};
        for (const field of limits) {
            const raw = draft[field.key].trim();
            if (!raw) continue;
            const count = Number(raw);
            const max = WORLD_RESIDENCY_LIMITS[field.key];
            if (!/^\d{1,10}$/.test(raw) || count < 1 || count > max) {
                return {value: null, error: `${field.label} must be a whole number from 1 to ${max.toLocaleString()}.`};
            }
            values[field.key] = count;
        }
        return {value: Object.keys(values).length ? {world: this.world(), ...values} : null, error: null};
    });
    protected readonly canApply = computed(() => {
        const candidate = this.candidate();
        return this.editable() && !this.pending() && !candidate.error && !equalBudget(candidate.value, this.baseline().value);
    });

    protected useDefaults(): void {
        if (this.editable() && !this.pending()) this.draft.set(draftFrom(null));
    }

    protected async apply(): Promise<void> {
        if (!this.canApply()) return;
        const {value} = this.candidate();
        const owner = this.baseline();
        const owned = () => !this.destroy.destroyed && this.editor.workspaceGeneration() === owner.generation &&
            this.world() === owner.world && this.editor.snapshot()?.active_scene_id === owner.activeScene;
        this.pending.set(true);
        this.error.set(null);
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            if (!owned() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (this.baseline() !== owner || !snapshot.project.world_regions?.some(region => region.world === owner.world)) {
                throw new Error('The selected world or its budgets changed. Review the current limits.');
            }
            const existing = snapshot.project.world_residency ?? [];
            const updated = existing.flatMap(entry => entry.world !== owner.world ? [entry] : value ? [value] : []);
            if (value && !existing.some(entry => entry.world === owner.world)) updated.push(value);
            await this.editor.execute({type: 'set_project', project: {...snapshot.project, world_residency: updated}},
                owner.generation, snapshot.revision);
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && owned()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await commit();
        } catch (error) {
            if (owned()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }
}

function draftFrom(value: WorldResidency | null): Record<WorldResidencyField, string> {
    return {
        max_resident_cells: value?.max_resident_cells == null ? '' : String(value.max_resident_cells),
        max_retained_cpu_bytes: value?.max_retained_cpu_bytes == null ? '' : String(value.max_retained_cpu_bytes),
        max_live_gpu_bytes: value?.max_live_gpu_bytes == null ? '' : String(value.max_live_gpu_bytes),
    };
}

function equalBudget(a: WorldResidency | null, b: WorldResidency | null): boolean {
    return limits.every(({key}) => (a?.[key] ?? null) === (b?.[key] ?? null));
}
