import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField, maxLength} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {PatrolAuthoring} from './patrol-authoring';
import {
    MAX_NAVIGATION_BYTES, SCENE_NAVIGATION_COMMAND, type SceneNavigation, validSceneNavigation,
} from '../../../../core/editor/npc-navigation.models';

const startingDraft: SceneNavigation = {
    schema_version: 1,
    cells: [{id: 'floor', min: [0, 0], max: [4, 4], floor_y: 0, ceiling_y: 3}],
    gates: [],
    followers: [],
};

@Component({
    selector: 'editor-scene-navigation-inspector',
    imports: [DecimalInput, FormField, PatrolAuthoring],
    templateUrl: './scene-navigation-inspector.html',
    styleUrl: './scene-navigation-inspector.scss',
})
export class SceneNavigationInspector {
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    protected readonly supported = computed(() => this.editor.capabilities()?.commands?.some(
        command => command.name === SCENE_NAVIGATION_COMMAND,
    ) ?? false);
    protected readonly navigation = computed(() => this.editor.snapshot()?.document.navigation ?? null);
    private readonly authoredText = computed(() => JSON.stringify(this.navigation() ?? startingDraft, null, 2));
    private readonly scope = computed(() => ({
        generation: this.editor.workspaceGeneration(),
        scene: this.editor.snapshot()?.active_scene_id,
    }), {equal: (a, b) => a.generation === b.generation && a.scene === b.scene});
    private readonly draft = linkedSignal({
        source: () => ({scope: this.scope(), text: this.authoredText()}),
        computation: ({text}) => ({text}),
    });
    protected readonly fields = form(this.draft, path => maxLength(path.text, MAX_NAVIGATION_BYTES));
    protected readonly pending = signal(false);
    protected readonly floorSelection = computed(() => this.editor.snapshot()?.selection?.length ?? 0);
    protected readonly clearance = signal('3');
    protected readonly status = linkedSignal({
        source: this.scope,
        computation: (): {text: string; failed: boolean} | null => null,
    });
    protected readonly canEdit = computed(() => this.editable() && !this.pending());
    protected readonly editingPatrol = linkedSignal({source: this.scope, computation: () => false});
    protected readonly objects = computed(() => this.editor.snapshot()?.document.entities ?? []);
    protected readonly patrolDraft = computed(() => {
        if (!this.editingPatrol()) return null;
        try {
            return this.parse(this.draft().text);
        } catch {
            return null;
        }
    });

    protected stagePatrol(next: SceneNavigation): void {
        if (!this.canEdit() || !this.patrolDraft()) return;
        try {
            const text = JSON.stringify(next, null, 2);
            this.parse(text);
            this.draft.set({text});
            this.status.set({text: 'Routes updated in the draft. Bake navigation to apply.', failed: false});
        } catch (error) {
            this.showError(error);
        }
    }

    protected async bake(): Promise<void> {
        if (!this.canEdit()) return;
        let navigation: SceneNavigation;
        try {
            navigation = this.parse(this.draft().text);
        } catch (error) {
            this.showError(error);
            return;
        }
        await this.publish(navigation);
    }

    protected async clear(): Promise<void> {
        if (this.navigation()) await this.publish(null);
    }

    protected async deriveFloorCells(clipObstacles = false): Promise<void> {
        if (!this.canEdit() || this.floorSelection() === 0 || this.floorSelection() > 256) return;
        const source = this.draft().text;
        const scope = this.scope();
        this.pending.set(true);
        try {
            const clearance = Number(this.clearance());
            if (!Number.isFinite(clearance) || clearance < 0.05 || clearance > 32) {
                throw new Error('Enter floor clearance from 0.05 to 32 metres.');
            }
            const draft = !this.navigation() && source === this.authoredText()
                ? {...startingDraft, cells: []} : this.parse(source);
            const added = clipObstacles ? await this.editor.navigationFloorCells(clearance, true)
                : await this.editor.navigationFloorCells(clearance);
            if (this.destroy.destroyed || scope !== this.scope() || source !== this.draft().text) return;
            const cells = new Map((clipObstacles ? [] : draft.cells).map(cell => [cell.id, cell]));
            for (const cell of added) cells.set(cell.id, cell);
            const text = JSON.stringify({...draft, cells: [...cells.values()]}, null, 2);
            this.parse(text);
            this.draft.set({text});
            const message = clipObstacles ? `Replaced the draft with ${added.length} collision-derived cells.`
                : `Added ${added.length} selected floor cells to the draft.`;
            const gatesNeedReview = clipObstacles && (draft.gates?.some(gate => gate.cells.some(cell => !cells.has(cell))) ?? false);
            const next = gatesNeedReview ? 'Update the gate cell references before baking.' : 'Review clearance and bake to apply.';
            this.status.set({text: `${message} ${next}`, failed: gatesNeedReview});
        } catch (error) {
            if (!this.destroy.destroyed && scope === this.scope()) this.showError(error);
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }

    protected async importFile(input: HTMLInputElement): Promise<void> {
        const file = input.files?.[0];
        input.value = '';
        if (!file || !this.canEdit()) return;
        const scope = this.scope();
        this.pending.set(true);
        try {
            if (file.size > MAX_NAVIGATION_BYTES) throw new Error('Navigation files must be at most 2 MiB.');
            const text = new TextDecoder('utf-8', {fatal: true}).decode(await file.arrayBuffer());
            this.parse(text);
            if (!this.destroy.destroyed && scope === this.scope()) {
                this.draft.set({text});
                this.status.set({text: 'Imported to the draft. Bake to apply it to this scene.', failed: false});
            }
        } catch (error) {
            if (!this.destroy.destroyed && scope === this.scope()) this.showError(error);
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }

    private async publish(navigation: SceneNavigation | null): Promise<void> {
        const revision = this.editor.snapshot()?.revision;
        if (!this.canEdit() || revision === undefined) return;
        const scope = this.scope();
        this.pending.set(true);
        this.status.set(null);
        try {
            await this.editor.execute({type: SCENE_NAVIGATION_COMMAND, navigation}, scope.generation, revision);
            if (!this.destroy.destroyed && scope === this.scope()) {
                this.status.set({text: navigation ? 'Navigation baked. Save the scene to keep it.' : 'Navigation cleared.', failed: false});
            }
        } catch (error) {
            if (!this.destroy.destroyed && scope === this.scope()) this.showError(error);
        } finally {
            if (!this.destroy.destroyed) this.pending.set(false);
        }
    }

    private parse(text: string): SceneNavigation {
        if (text.length > MAX_NAVIGATION_BYTES || new TextEncoder().encode(text).length > MAX_NAVIGATION_BYTES) {
            throw new Error('Navigation JSON must be at most 2 MiB.');
        }
        const value: unknown = JSON.parse(text);
        if (!validSceneNavigation(value)) {
            throw new Error('Use schema version 1 with 1–2,048 cells, ordered bounds and valid gate and follower references.');
        }
        return value;
    }

    private showError(error: unknown): void {
        this.status.set({text: error instanceof Error ? error.message : String(error), failed: true});
    }
}
