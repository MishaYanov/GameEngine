import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {EntityKey} from '../../../../core/editor/editor.models';
import type {RemovedVariantChild} from '../../../../core/editor/linked-prefabs.models';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {PropPreviewService} from './prop-preview.service';
import {type PropWorkspaceObject, PropWorkspaceService} from './prop-workspace.service';

@Component({
    selector: 'editor-prop-variant-structure',
    imports: [EditorDialog, FormField],
    template: `
        <div class="actions">
            <button type="button" [disabled]="!prop.canEditDraft()" (click)="beginAdd()">Add Child…</button>
            @if (object().parent !== null) {
                <button type="button" [disabled]="!prop.canEditDraft()" (click)="removeChild()">Remove Child</button>
            }
        </div>
        @if (removedChildren().length) {
            <details>
                <summary>Removed children</summary>
                <ul>
                    @for (child of removedChildren(); track child.key) {
                        <li>
                            <span>{{ child.name }}</span>
                            <button type="button" [disabled]="!canRestore(child)"
                                    (click)="restoreChild(child)" [attr.aria-label]="'Restore Child ' + child.name">Restore</button>
                        </li>
                    }
                </ul>
            </details>
        }
        <editor-dialog [(open)]="open" title="Add Variant Child" [renderFields]="false"
                       [closeBlocked]="prop.draftPending()" [config]="{width: '32rem'}">
            <p>Parent {{ object().name }}</p>
            <fieldset [disabled]="!prop.canEditDraft()">
                <legend>Local child</legend>
                <label>Child name
                    <input [formField]="fields.name" autocomplete="off"/>
                </label>
            </fieldset>
            @if (nameProblem(); as message) { <p role="status">{{ message }}</p> }
            @if (prop.error(); as message) { <p role="alert">{{ message }}</p> }
            <button dialog-actions type="button" [disabled]="!canAdd()" (click)="add()">Add Child</button>
        </editor-dialog>
    `,
    styles: `
        .actions, li {display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2)}
        details {margin-block: var(--space-2)}
        ul {display: grid; gap: var(--space-1); padding-inline-start: var(--space-2)}
        fieldset {min-inline-size: 0; margin: 0; padding: var(--space-2)}
        label {display: grid; gap: var(--space-1)}
        p {margin-block: var(--space-2)}
    `,
})
export class PropVariantStructure {
    readonly object = input.required<PropWorkspaceObject>();
    readonly removedChildren = input.required<readonly RemovedVariantChild[]>();

    protected readonly prop = inject(PropWorkspaceService);
    private readonly preview = inject(PropPreviewService);
    private readonly lifetime = inject(DestroyRef);
    protected readonly open = linkedSignal({
        source: () => [this.prop.draft()?.draft_id, this.object().key], computation: () => false,
    });
    private readonly name = signal({name: ''});
    protected readonly fields = form(this.name);
    protected readonly nameProblem = computed(() => {
        const name = this.name().name.trim();
        return this.name().name && (!name || /\p{Cc}/u.test(name) || new TextEncoder().encode(name).length > 1_024)
            ? 'Use a visible child name up to 1,024 UTF-8 bytes.' : null;
    });
    protected readonly canAdd = computed(() => this.open() && this.prop.canEditDraft() &&
        !!this.name().name.trim() && !this.nameProblem());

    protected beginAdd(): void {
        if (!this.prop.canEditDraft()) return;
        this.fields().reset({name: ''});
        this.open.set(true);
    }

    protected async add(): Promise<void> {
        if (!this.canAdd()) return;
        const draftId = this.prop.draft()?.draft_id, parent = this.object().key;
        const existing = new Set(this.prop.document()?.objects.map(object => object.key));
        const name = this.name().name.trim();
        if (!await this.prop.editDraft({type: 'variant_add_child', parent, name}) || !this.current(draftId)) return;
        this.open.set(false);
        const child = this.prop.document()?.objects.find(object => object.parent === parent && !existing.has(object.key));
        if (child) await this.preview.select(child.key);
    }

    protected async removeChild(): Promise<void> {
        const draftId = this.prop.draft()?.draft_id, {key, parent} = this.object();
        if (parent === null || !this.prop.canEditDraft()) return;
        if (await this.prop.editDraft({type: 'variant_remove_subtree', source_entity: key}) && this.current(draftId)) {
            await this.preview.select(parent);
        }
    }

    protected canRestore(child: RemovedVariantChild): boolean {
        return this.prop.canEditDraft() &&
            (child.parent === null || !!this.prop.document()?.objects.some(object => object.key === child.parent));
    }

    protected async restoreChild(child: RemovedVariantChild): Promise<void> {
        const draftId = this.prop.draft()?.draft_id;
        if (this.canRestore(child) &&
            await this.prop.editDraft({type: 'variant_restore_subtree', source_entity: child.key}) && this.current(draftId)) {
            await this.preview.select(child.key);
        }
    }

    private current(draftId: EntityKey | undefined): boolean {
        return !this.lifetime.destroyed && this.prop.draft()?.draft_id === draftId;
    }
}
