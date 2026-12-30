import {computed, DestroyRef, effect, inject, Injectable, signal} from '@angular/core';
import {
    type Collider,
    CommandBuilder,
    type EditorCommand,
    type EntityKey,
    type SceneEntity,
    type Transform,
    type Vec3
} from '../../../core/editor/editor.models';
import {EditorService} from '../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../core/editor/viewport-editor.service';
import {pathSelectionProblem, type PathPlacement} from './inspector-panel/path-placement';
import {createPathRun, pathGeometry, PathRollbackError, type PathRecipe, type PathRun} from './inspector-panel/path-geometry';
import {
    changeColliderInteraction, COLLIDER_NUMBER_ERROR, normalizeCollider, replaceColliderShape, sameCollider,
    type ColliderInteractionChange, type ColliderKind,
} from './collider/collider';

export type InspectorField =
    | 'name'
    | TransformField
    | 'collider';


export type TransformField =
    | 'position'
    | 'rotation'
    | 'scale';

export interface TransformFieldEdit {
    readonly field: TransformField;
    readonly axis: 0 | 1 | 2;
    readonly value: number;
    readonly linked?: boolean;
}

export type MeshSetupEdit = Pick<Extract<EditorCommand, {type: 'setup_selected_meshes'}>, 'base_color' | 'add_missing_colliders'>;

const TRANSFORM_FIELDS = ['position', 'rotation', 'scale'] as const;
const IDENTITY_LOCAL_TRANSFORM: Transform = {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]};

function linkedVector(original: Vec3, {field, axis, value}: TransformFieldEdit): Vec3 | null {
    const start = original[axis];
    if (field !== 'scale') {
        const offset = value - start;
        return [original[0] + offset, original[1] + offset, original[2] + offset];
    }
    if (start !== 0) {
        const factor = value / start;
        return [original[0] * factor, original[1] * factor, original[2] * factor];
    }
    if (value === 0) return original;
    // A collapsed vector can be restored uniformly. A single zero axis has no proportional edit.
    return original.every(component => component === 0) ? [value, value, value] : null;
}

interface FieldEdit {
    readonly field: InspectorField;
    readonly sceneId: string;
    readonly generation: number;
    readonly original: SceneEntity;
    readonly label: string;
    entity: SceneEntity;
    pending: EditorCommand | null;
    draining: boolean;
    cancelled: boolean;
    failed: boolean;
    changed: boolean;
    invalid: boolean;
}

/** Workspace drafts and edit lifetimes. Rust remains the document/history owner. */
@Injectable()
export class SceneEditingService {
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService, {optional: true});
    readonly blocked = signal(false);
    private readonly draft = signal<{ edit: FieldEdit; entity: SceneEntity } | null>(null);
    private readonly owner = signal<FieldEdit | null>(null);
    private readonly ownRequests = signal(0);
    private readonly rollbackFailed = signal(false);
    private readonly failedPath = signal<PathRollbackError | null>(null);
    private readonly pathRecovery = computed(() => {
        const failure = this.failedPath();
        const snapshot = this.editor.snapshot();
        return failure && failure.generation === this.editor.workspaceGeneration() && failure.scene === snapshot?.active_scene_id &&
            failure.label === snapshot.transaction && snapshot.mode === 'edit' ? failure : null;
    });
    readonly needsRecovery = computed(() => this.rollbackFailed() || !!this.pathRecovery());
    private readonly transitioning = signal(false);
    private readonly errorState = signal<string | null>(null);
    readonly error = this.errorState.asReadonly();

    readonly selectedEntity = computed(() => {
        const snapshot = this.editor.snapshot();
        const key = snapshot?.selection[0];
        return snapshot?.document.entities.find(entity => entity.key === key) ?? null;
    });
    readonly entity = computed(() => {
        const selected = this.selectedEntity();
        const draft = this.draft();
        const state = this.viewport?.state();
        const preview = state?.gesture === 'transform' ? state.transform_preview : null;
        if (selected && preview?.key === selected.key) return {...selected, transform: preview.transform};
        return draft?.entity.key === selected?.key ? draft?.entity ?? selected : selected;
    });
    readonly batchSelection = computed(() => {
        const snapshot = this.editor.snapshot();
        if (!snapshot || snapshot.selection.length < 2) return [];
        const selected = new Set(snapshot.selection);
        return snapshot.document.entities.filter(entity => selected.has(entity.key));
    });
    readonly ownsTransaction = computed(() => this.owner() !== null);
    private readonly pathRuns = signal<readonly PathRun[]>([]);
    readonly pathRun = computed(() => {
        const objects = this.batchSelection();
        const generation = this.editor.workspaceGeneration();
        const scene = this.editor.snapshot()?.active_scene_id;
        return this.pathRuns().find(run => run.generation === generation && run.scene === scene &&
            run.keys.length === objects.length && objects.every((item, i) => item.key === run.keys[i] && !item.parent)) ?? null;
    });

    private rememberPath(run: PathRun): void {
        // Reused native keys after undo must displace the previous recipe.
        const keys = new Set(run.keys);
        this.pathRuns.update(history => [run, ...history.filter(item => item.generation === run.generation &&
            (item.scene !== run.scene || !item.keys.some(key => keys.has(key))))].slice(0, 64));
    }

    readonly hasChanges = computed(() => this.draft()?.edit.changed ?? false);
    readonly ready = computed(() => {
        const snapshot = this.editor.snapshot();
        return this.editor.nativeAvailable && !this.blocked() && !this.transitioning() &&
            snapshot?.mode === 'edit' &&
            (snapshot.transaction === null || this.ownsTransaction()) &&
            (!this.editor.busy() || this.ownRequests() > 0);
    });
    readonly editable = computed(() => this.ready() && !this.rollbackFailed());
    private active: FieldEdit | null = null;
    private queue: Promise<void> = Promise.resolve();
    private colliderActions: Promise<boolean> = Promise.resolve(true);
    private colliderActionCount = 0;
    private destroyed = false;

    constructor() {
        effect(() => {
            const edit = this.draft()?.edit ?? this.owner();
            if (edit && !edit.cancelled && (this.blocked() || !this.isCurrent(edit))) void this.cancel();
        });
        inject(DestroyRef).onDestroy(() => {
            this.destroyed = true;
            void this.cancel();
        });
    }

    dismissError(message: string | null): void {
        if (!this.needsRecovery() && this.errorState() === message) this.errorState.set(null);
    }

    begin(field: InspectorField): void {
        if (this.destroyed || !this.editable()) return;
        const entity = this.entity();
        if (!entity) return;
        if (this.active?.field === field && this.active.entity.key === entity.key) return;
        void this.commit();
        this.errorState.set(null);
        const edit: FieldEdit = {
            field, sceneId: this.editor.snapshot()!.active_scene_id,
            generation: this.editor.workspaceGeneration(),
            original: entity, entity, label: `Edit ${field}`,
            pending: null, draining: false, cancelled: false, failed: false, changed: false, invalid: false,
        };
        this.active = edit;
        this.draft.set({edit, entity});
    }

    rename(name: string): void {
        this.begin('name');
        const edit = this.active;
        if (!edit || edit.field !== 'name' || !this.editable()) return;
        // Keep incomplete text in the draft without sending an invalid rename.
        edit.entity = {...edit.entity, name};
        this.draft.set({edit, entity: edit.entity});
        if (!name.trim() || /\p{Cc}/u.test(name) || new TextEncoder().encode(name).length > 1024) {
            edit.pending = null;
            this.errorState.set('Use a visible name without control characters (up to 1,024 UTF-8 bytes).');
            return;
        }
        this.errorState.set(null);
        this.update(edit, CommandBuilder.rename(edit.entity.key, name));
    }

    transform(change: TransformFieldEdit): void {
        if (!Number.isFinite(change.value) || !Number.isFinite(Math.fround(change.value))) {
            this.errorState.set('Transform values must fit a finite 32-bit number.');
            return;
        }
        this.begin(change.field);
        const edit = this.active;
        if (!edit || edit.field !== change.field || !this.editable()) return;
        // Derive each linked preview from the same starting vector, including when a draft crosses zero.
        const vector = change.linked
            ? linkedVector(edit.original.transform[change.field], change)
            : edit.entity.transform[change.field];
        if (vector === null) {
            this.errorState.set('Unlink Scale to change a zero axis independently.');
            return;
        }
        const values: [number, number, number] = [...vector];
        values[change.axis] = change.value;
        if (!values.every(value => Number.isFinite(Math.fround(value)))) {
            this.errorState.set('Linked transform values must fit a finite 32-bit number.');
            return;
        }
        edit.entity = {...edit.entity, transform: {...edit.entity.transform, [change.field]: values}};
        this.errorState.set(null);
        this.update(edit, CommandBuilder.transforms([{
            key: edit.entity.key,
            transform: edit.entity.transform
        }], 'local'));
    }

    batchTransform(change: TransformFieldEdit): Promise<boolean> {
        const capture = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        const value = Math.fround(change.value);
        if (!capture || capture.selection.length < 2 || !Number.isFinite(value)) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const latest = this.editor.snapshot();
            if (!latest || latest.mode !== 'edit' || latest.transaction !== null ||
                generation !== this.editor.workspaceGeneration() || latest.active_scene_id !== capture.active_scene_id ||
                latest.selection.length !== capture.selection.length ||
                latest.selection.some((key, index) => key !== capture.selection[index])) {
                throw new Error('The selected objects changed. Select the objects and edit the transform again.');
            }
            const selection = this.batchSelection();
            if (selection.length !== latest.selection.length) {
                throw new Error('An object is no longer available for this transform edit.');
            }
            const edits = selection.flatMap(object => {
                const vector = object.transform[change.field];
                if (vector[change.axis] === value) return [];
                const edited: [number, number, number] = [...vector];
                edited[change.axis] = value;
                return [{key: object.key, transform: {...object.transform, [change.field]: edited}}];
            });
            if (edits.length) await this.execute(CommandBuilder.transforms(edits, 'local'), generation);
            this.errorState.set(null);
        });
    }

    placeAlongPath(placements: readonly PathPlacement[]): Promise<boolean> {
        const captured = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        if (!captured || !this.editable() || placements.length < 2) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const current = this.editor.snapshot();
            const objects = this.batchSelection();
            if (!current || this.editor.workspaceGeneration() !== generation || current.mode !== 'edit' ||
                current.transaction !== null || current.active_scene_id !== captured.active_scene_id ||
                current.revision !== captured.revision || current.selection.length !== placements.length ||
                objects.length !== placements.length || objects.some(({key}, i) => key !== placements[i].key)) {
                throw new Error('The scene or selection changed. Review the path placement again.');
            }
            const problem = pathSelectionProblem(objects);
            if (problem) throw new Error(problem);
            const edits = objects.flatMap(({key, transform}, i) => {
                const position = placements[i].position;
                if (!position.every(value => Number.isFinite(Math.fround(value)))) {
                    throw new Error('Path points must fit finite 32-bit coordinates.');
                }
                if (position.every((value, axis) => Math.fround(value) === Math.fround(transform.position[axis]))) return [];
                return [{key, transform: {...transform, position}}];
            });
            if (edits.length) await this.execute(CommandBuilder.transforms(edits, 'local'), generation);
            this.errorState.set(null);
        });
    }

    generatePath(recipe: PathRecipe, regenerate: boolean): Promise<boolean> {
        const captured = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        const run = this.pathRun();
        if (!captured || !this.editable()) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const current = this.editor.snapshot();
            const objects = this.batchSelection();
            if (!current || current.active_scene_id !== captured.active_scene_id || generation !== this.editor.workspaceGeneration() ||
                current.revision !== captured.revision || current.mode !== 'edit' || current.transaction !== null ||
                current.selection.length !== captured.selection.length || current.selection.some((key, i) => key !== captured.selection[i]) ||
                pathSelectionProblem(objects) || objects.some(item => item.parent)) {
                throw new Error('Review the path with the same scene root selection.');
            }
            const geometry = pathGeometry(recipe);
            if (typeof geometry === 'string') throw new Error(geometry);
            if (regenerate) {
                if (!run || run !== this.pathRun() || run.recipe.kind !== recipe.kind || run.keys.length !== recipe.count) {
                    throw new Error('Select one generated run and keep its type and count to regenerate in place.');
                }
                const edits = run.keys.map((key, i) => ({key, transform: geometry.transforms[i]}));
                await this.execute(CommandBuilder.transforms(edits), generation);
                this.rememberPath({...run, recipe});
            } else {
                const created = await createPathRun(this.editor, current, generation, recipe, geometry.transforms,
                    () => this.destroyed || this.blocked());
                this.rememberPath(created);
            }
            this.errorState.set(null);
        });
    }

    setupSelectedMeshes(edit: MeshSetupEdit): Promise<boolean> {
        const captured = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        if (!captured || captured.selection.length < 2 || !this.ready()) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const latest = this.editor.snapshot();
            if (!latest || this.editor.workspaceGeneration() !== generation || latest.active_scene_id !== captured.active_scene_id ||
                latest.mode !== 'edit' || latest.transaction !== null || latest.selection.length !== captured.selection.length ||
                latest.selection.some((key, index) => key !== captured.selection[index])) {
                throw new Error('The mesh selection changed. Review the selected objects and apply the setup again.');
            }
            await this.execute({type: 'setup_selected_meshes', keys: latest.selection, ...edit}, generation);
            this.errorState.set(null);
        });
    }

    setActive(active: boolean): Promise<boolean> {
        const capture = this.editor.snapshot();
        const key = capture?.selection[0];
        const generation = this.editor.workspaceGeneration();
        if (!capture || !key || !this.editable()) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const snapshot = this.editor.snapshot();
            if (generation !== this.editor.workspaceGeneration() || snapshot?.mode !== 'edit' ||
                snapshot.active_scene_id !== capture.active_scene_id || snapshot.transaction !== null ||
                snapshot.selection.length !== 1 || snapshot.selection[0] !== key) return;
            await this.execute({type: 'set_object_active', key, active}, generation);
            this.errorState.set(null);
        });
    }

    resetTransform(field: TransformField | 'all' = 'all'): Promise<boolean> {
        const context = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        const key = context?.selection[0];
        if (!context || !key || !this.editable()) return Promise.resolve(false);
        return this.withCommittedEdit(async () => {
            const snapshot = this.editor.snapshot();
            if (this.editor.workspaceGeneration() !== generation || snapshot?.active_scene_id !== context.active_scene_id ||
                snapshot.mode !== 'edit' || snapshot.transaction !== null || snapshot.selection[0] !== key) return;
            const entity = snapshot.document.entities.find(candidate => candidate.key === key);
            const fields = field === 'all' ? TRANSFORM_FIELDS : [field];
            if (!entity || fields.every(channel =>
                entity.transform[channel].every((value, axis) => value === IDENTITY_LOCAL_TRANSFORM[channel][axis]))) return;
            const transform = field === 'all' ? IDENTITY_LOCAL_TRANSFORM :
                {...entity.transform, [field]: IDENTITY_LOCAL_TRANSFORM[field]};
            await this.execute(CommandBuilder.transforms([{key, transform}], 'local'), generation);
            this.errorState.set(null);
        });
    }

    /** Finish queued preview updates before Save, Play, Undo, or selection changes. */
    commit(): Promise<boolean> {
        const edit = this.active;
        if (!edit) return this.enqueue(async () => !this.owner()?.failed && !this.pathRecovery());
        this.active = null;
        if (edit.field === 'name' && (!edit.entity.name.trim() || /\p{Cc}/u.test(edit.entity.name) ||
            new TextEncoder().encode(edit.entity.name).length > 1024)) edit.cancelled = true;
        if (edit.invalid) edit.cancelled = true;
        return this.enqueue(async () => {
            if (edit.cancelled || this.destroyed || !this.isCurrent(edit)) {
                await this.rollback(edit);
                return !edit.failed;
            }
            if (edit.failed) return false;
            try {
                if (this.owner() === edit) {
                    await this.execute(CommandBuilder.commit(), edit.generation);
                    this.owner.set(null);
                }
                this.clearDraft(edit);
                return true;
            } catch (error) {
                await this.rejectEdit(edit, error);
                return false;
            }
        });
    }

    cancel(): Promise<boolean> {
        const edit = this.active ?? this.draft()?.edit ?? this.owner();
        const message = this.errorState();
        const recovery = this.pathRecovery();
        if (!edit) return this.enqueue(async () => {
            if (recovery && recovery === this.pathRecovery()) {
                await this.execute(CommandBuilder.cancel(), recovery.generation);
                this.failedPath.set(null);
            }
            this.dismissError(message);
            return true;
        });
        if (this.active === edit) this.active = null;
        edit.cancelled = true;
        edit.pending = null;
        if (this.draft()?.edit === edit) this.draft.set({edit, entity: edit.original});
        return this.enqueue(async () => {
            try {
                await this.rollback(edit);
                this.dismissError(message);
            } catch (error) {
                edit.failed = true;
                this.rollbackFailed.set(true);
                throw error;
            }
            return this.owner() !== edit;
        });
    }

    collider(next: Collider | null): void {
        if (this.destroyed || !this.editable()) return;
        this.begin('collider');
        const edit = this.active;
        if (!edit || edit.field !== 'collider' || !this.isCurrent(edit)) return;
        let collider: Collider | null;
        try {
            collider = normalizeCollider(next);
        } catch {
            this.invalidateCollider();
            return;
        }
        const wasInvalid = edit.invalid;
        edit.invalid = false;
        this.errorState.set(null);
        if (!wasInvalid && sameCollider(edit.entity.collider, collider)) return;
        edit.entity = {...edit.entity, collider};
        this.update(edit, CommandBuilder.collider(edit.entity.key, collider));
    }

    invalidateCollider(): void {
        this.begin('collider');
        const edit = this.active;
        if (!edit || edit.field !== 'collider' || !this.editable()) return;
        edit.invalid = true;
        edit.pending = null;
        this.errorState.set(COLLIDER_NUMBER_ERROR);
    }

    replaceCollider(kind: ColliderKind): Promise<boolean> {
        return this.applyColliderChange(collider => replaceColliderShape(kind, collider));
    }

    changeColliderInteraction(change: ColliderInteractionChange): Promise<boolean> {
        return this.applyColliderChange(collider => collider ? changeColliderInteraction(collider, change) : null);
    }

    private applyColliderChange(update: (collider: Collider | null) => Collider | null): Promise<boolean> {
        const context = this.editor.snapshot();
        const generation = this.editor.workspaceGeneration();
        const key = context?.selection[0];
        if (!context || context.mode !== 'edit' || !key || this.destroyed) return Promise.resolve(false);
        const current = () => {
            const snapshot = this.editor.snapshot();
            return !this.destroyed && this.editor.workspaceGeneration() === generation &&
                snapshot?.mode === 'edit' && snapshot.active_scene_id === context.active_scene_id && snapshot.selection[0] === key;
        };
        // Each intent reads the latest dimensions and other filter bits after its predecessor commits.
        this.colliderActionCount++;
        const result = this.colliderActions.then(async () => {
            if (!current()) return false;
            let applied = false;
            const completed = await this.commitAndRun(async () => {
                if (!current()) return;
                const entity = this.editor.snapshot()!.document.entities.find(entity => entity.key === key);
                if (!entity) return;
                const collider = normalizeCollider(update(entity.collider ?? null));
                if (!sameCollider(entity.collider, collider)) {
                    try {
                        await this.execute(CommandBuilder.collider(key, collider), generation);
                    } catch (error) {
                        if (current()) throw error;
                        return;
                    }
                }
                applied = true;
            });
            return completed && applied;
        });
        this.colliderActions = result.catch(error => {
            if (current()) this.report(error);
            return false;
        }).finally(() => this.colliderActionCount--);
        return this.colliderActions;
    }

    async select(key: EntityKey): Promise<void> {
        await this.selectMany([key]);
    }

    async selectMany(keys: readonly EntityKey[]): Promise<void> {
        await this.withCommittedEdit(async () => {
            const snapshot = this.editor.snapshot();
            if (snapshot?.mode !== 'edit' || snapshot.transaction !== null) return;
            if (snapshot.selection.length === keys.length && keys.every((key, index) => snapshot.selection[index] === key)) return;
            const known = new Set(snapshot.document.entities.map(entity => entity.key));
            if (keys.some(key => !known.has(key))) return;
            await this.execute(CommandBuilder.select(keys));
            this.errorState.set(null);
        });
    }

    /** Reserve the editing surface through the commit and the following action. */
    async withCommittedEdit(action: () => Promise<void>): Promise<boolean> {
        const generation = this.editor.workspaceGeneration();
        const sceneId = this.editor.snapshot()?.active_scene_id;
        while (this.colliderActionCount > 0) await this.colliderActions;
        if (this.editor.workspaceGeneration() !== generation || this.editor.snapshot()?.active_scene_id !== sceneId) return false;
        return this.commitAndRun(action);
    }

    private async commitAndRun(action: () => Promise<void>): Promise<boolean> {
        if (!this.ready()) return false;
        const completion = this.commit();
        this.transitioning.set(true);
        try {
            if (!await completion || this.destroyed || this.blocked()) return false;
            await action();
            return true;
        } catch (error) {
            this.report(error);
            return false;
        } finally {
            this.transitioning.set(false);
        }
    }

    private update(edit: FieldEdit, command: EditorCommand): void {
        edit.changed = edit.entity.name !== edit.original.name || !sameCollider(edit.entity.collider, edit.original.collider) ||
            TRANSFORM_FIELDS.some(field =>
                edit.entity.transform[field].some((value, axis) => value !== edit.original.transform[field][axis]));
        this.draft.set({edit, entity: edit.entity});
        // At most one preview command waits behind the command in flight.
        edit.pending = command;
        if (edit.draining) return;
        edit.draining = true;
        void this.enqueue(async () => {
            try {
                if (!this.isCurrent(edit) || this.destroyed) edit.cancelled = true;
                if (edit.cancelled || edit.failed) return true;
                if (this.owner() && this.owner() !== edit) {
                    throw new Error('Discard the previous edit before changing another property.');
                }
                if (!this.owner()) {
                    this.owner.set(edit);
                    // A rejected response may still have opened the transaction;
                    // rollback checks the recovered authoritative snapshot.
                    await this.execute(CommandBuilder.begin(edit.label), edit.generation);
                }
                while (edit.pending && !edit.cancelled && !edit.failed) {
                    const pending = edit.pending;
                    edit.pending = null;
                    await this.execute(pending, edit.generation);
                }
                return true;
            } catch (error) {
                await this.rejectEdit(edit, error);
                return false;
            } finally {
                edit.draining = false;
            }
        });
    }

    private isCurrent(edit: FieldEdit): boolean {
        const snapshot = this.editor.snapshot();
        return this.editor.workspaceGeneration() === edit.generation &&
            snapshot?.mode === 'edit' && snapshot.active_scene_id === edit.sceneId &&
            snapshot.selection[0] === edit.entity.key &&
            snapshot.document.entities.some(entity => entity.key === edit.entity.key);
    }

    private async rollback(edit: FieldEdit): Promise<void> {
        if (this.owner() === edit) {
            const snapshot = this.editor.snapshot();
            if (this.editor.workspaceGeneration() === edit.generation && snapshot?.mode === 'edit' &&
                snapshot.active_scene_id === edit.sceneId && snapshot.transaction === edit.label) {
                await this.execute(CommandBuilder.cancel(), edit.generation);
            }
            this.owner.set(null);
            this.rollbackFailed.set(false);
        }
        if (this.draft()?.edit === edit && edit.field === 'collider' && this.errorState() === COLLIDER_NUMBER_ERROR) {
            this.errorState.set(null);
        }
        this.clearDraft(edit);
    }

    private async rejectEdit(edit: FieldEdit, error: unknown): Promise<void> {
        edit.failed = true;
        edit.pending = null;
        if (this.active === edit) this.active = null;
        try {
            await this.rollback(edit);
        } catch (rollbackError) {
            this.rollbackFailed.set(true);
            this.report(`${error instanceof Error ? error.message : String(error)} Cancellation failed: ${String(rollbackError)}`);
            return;
        }
        // A queued field rejected behind a failed rollback must leave the original retry reason visible.
        if (this.isCurrent(edit) && !this.rollbackFailed()) this.report(error);
    }

    private clearDraft(edit: FieldEdit): void {
        if (this.draft()?.edit === edit) this.draft.set(null);
    }

    private async execute(command: EditorCommand, generation = this.editor.workspaceGeneration()): Promise<void> {
        this.ownRequests.update(count => count + 1);
        try {
            await this.editor.execute(command, generation, this.editor.snapshot()?.revision);
        } finally {
            this.ownRequests.update(count => count - 1);
        }
    }

    private enqueue(action: () => Promise<boolean>): Promise<boolean> {
        const result = this.queue.then(action).catch(error => {
            this.report(error);
            return false;
        });
        this.queue = result.then(() => undefined);
        return result;
    }

    private report(error: unknown): void {
        if (error instanceof PathRollbackError) this.failedPath.set(error);
        this.errorState.set(error instanceof Error ? error.message : String(error));
    }

}
