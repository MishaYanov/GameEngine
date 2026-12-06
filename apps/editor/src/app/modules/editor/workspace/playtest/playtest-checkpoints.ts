import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {EditorCommand, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {SceneEditingService} from '../scene-editing.service';
import {sceneReferenceOptions} from '../scene-reference-options';

const prefix = 'playtest_checkpoint_';
const checkpointPattern = /^[a-zA-Z0-9_-]{1,64}$/;

@Component({
    selector: 'editor-playtest-checkpoints',
    imports: [FormField, EditorSearchPicker],
    template: `
        <details>
            <summary>Playtest Checkpoints</summary>
            <fieldset [disabled]="!available()">
                <legend>Route checkpoints</legend>
                @for (item of checkpoints(); track item.name) {
                    <div class="row">
                        <span>{{ item.name }}</span>
                        <span>{{ item.target }}</span>
                        <button type="button" [attr.aria-label]="'Remove checkpoint ' + item.name" (click)="remove(item.name)">Remove</button>
                    </div>
                }
                <label>Checkpoint name <input [formField]="fields.name"/></label>
                <editor-search-picker label="Checkpoint sensor" placeholder="Find an enabled sensor…" [options]="sensors()"
                    [value]="fields.sensor().value() || null" [disabled]="!available()" (picked)="chooseSensor($event)"/>
                <small>{{ checkpointHelp }}</small>
                @if (error(); as message) { <p role="alert">{{ message }}</p> }
                <button type="button" [disabled]="!canAdd()" (click)="add()">Add Checkpoint</button>
            </fieldset>
        </details>
    `,
    styles: [`
        :host {display: block; min-width: 0}
        summary {cursor: var(--cursor-action)}
        fieldset, label {display: grid; gap: var(--space-2)}
        fieldset {min-width: 0; margin-block-start: var(--space-2)}
        .row {display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2)}
        input {width: 100%; box-sizing: border-box}
        p {margin: 0}
    `],
})
export class PlaytestCheckpoints {
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    private readonly owner = computed(() => ({
        generation: this.editor.workspaceGeneration(), scene: this.editor.snapshot()?.active_scene_id,
    }), {equal: (a, b) => a.generation === b.generation && a.scene === b.scene});
    private readonly draft = linkedSignal({source: this.owner, computation: () => ({name: '', sensor: ''})});
    private readonly pending = signal(false);
    protected readonly fields = form(this.draft);
    protected readonly error = linkedSignal({source: this.owner, computation: (): string | null => null});
    protected readonly available = computed(() => this.editable() && !this.pending() && this.editor.snapshot()?.mode === 'edit');
    protected readonly checkpointHelp = 'Use up to 44 letters, digits, hyphens, or underscores. The player crossing a bound sensor records that checkpoint.';
    protected readonly sensors = computed(() => {
        const entities = this.editor.snapshot()?.document.entities ?? [];
        const parents = new Map(entities.map(entity => [entity.key, entity]));
        const active = (entity: SceneEntity) => {
            let item: SceneEntity | undefined = entity;
            for (let count = 0; item && count < parents.size; count++) {
                if (item.active === false) return false;
                if (item.parent == null) return true;
                item = parents.get(item.parent);
            }
            return false;
        };
        const eligible = new Set(entities.filter(object => object.collider?.interaction?.sensor &&
            object.collision_enabled !== false && active(object)).map(object => object.key));
        return sceneReferenceOptions(entities).filter(option => eligible.has(option.id));
    });
    private readonly bindings = computed(() => this.editor.snapshot()?.document.bindings ?? {});
    protected readonly checkpoints = computed(() => {
        const options = new Map(this.sensors().map(option => [option.id, option.label]));
        return Object.entries(this.bindings()).filter(([name]) => name.startsWith(prefix) && checkpointPattern.test(name.slice(prefix.length)))
            .map(([name, key]) => ({name: name.slice(prefix.length), target: options.get(key) ?? `${key} (unavailable sensor)`}));
    });
    protected readonly canAdd = computed(() => {
        const {name, sensor} = this.draft();
        return this.available() && name.length <= 64 - prefix.length && checkpointPattern.test(name) && !Object.hasOwn(this.bindings(), prefix + name) &&
            this.sensors().some(option => option.id === sensor);
    });

    protected chooseSensor(id: string): void {
        if (this.available() && this.sensors().some(option => option.id === id)) this.fields.sensor().value.set(id);
    }

    protected async add(): Promise<void> {
        const {name, sensor} = this.draft();
        if (!this.canAdd()) return;
        const checkpoint = prefix + name;
        if (await this.apply(checkpoint, {kind: 'assign_new', key: sensor}, undefined)) {
            this.draft.set({name: '', sensor: ''});
        }
    }

    protected async remove(name: string): Promise<void> {
        const checkpoint = prefix + name;
        const source = this.bindings()[checkpoint];
        if (this.available() && source && this.checkpoints().some(item => item.name === name)) {
            await this.apply(checkpoint, {kind: 'clear'}, source);
        }
    }

    private async apply(name: string, target: Extract<EditorCommand, {type: 'set_scene_binding'}>['target'], source: string | undefined): Promise<boolean> {
        const owner = this.owner();
        if (owner.scene === undefined) return false;
        const scene = owner.scene;
        const current = () => !this.destroy.destroyed && this.owner() === owner;
        this.pending.set(true);
        this.error.set(null);
        let applied = false;
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            if (!current() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (this.bindings()[name] !== source || (target.kind === 'assign_new' && !this.sensors().some(option => option.id === target.key))) {
                throw new Error('The checkpoint or sensor changed. Review the scene before applying this edit.');
            }
            await this.editor.execute({type: 'set_scene_binding', scene_id: scene, name, target}, owner.generation, snapshot.revision);
            applied = current();
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && current()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await commit();
            return applied;
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
            return false;
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }
}
