import {Component, computed, DestroyRef, effect, inject, input, output, signal, untracked} from '@angular/core';
import type {SceneId} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {WorldCanopyStatus} from '../../../../core/editor/world-authoring.models';

@Component({
    selector: 'editor-world-canopy',
    templateUrl: './world-canopy.html',
    styleUrl: './world-canopy.scss',
})
export class WorldCanopyTools {
    readonly worldId = input.required<SceneId>();
    readonly cellId = input.required<SceneId>();
    readonly activeSceneId = input<SceneId | null>(null);
    readonly canOpen = input(false);
    readonly canEdit = input(false);
    readonly openWorld = output<SceneId>();
    protected readonly pending = signal<'status' | 'rebuild' | null>(null);
    protected readonly error = signal<string | null>(null);
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    private readonly statuses = signal<readonly WorldCanopyStatus[]>([]);
    protected readonly selected = computed(() => this.statuses().find(status => status.scene_id === this.cellId()));
    private identity = 0;

    constructor() {
        effect(() => {
            const world = this.worldId();
            const generation = this.editor.workspaceGeneration();
            const revision = this.editor.snapshot()?.revision;
            untracked(() => {
                this.statuses.set([]);
                if (revision !== undefined) void this.load(world, generation);
            });
        });
    }

    protected async rebuild(): Promise<void> {
        const world = this.worldId();
        const cell = this.cellId();
        if (world !== this.activeSceneId() || !this.canEdit() || this.pending()) return;
        const generation = this.editor.workspaceGeneration();
        this.error.set(null);
        this.pending.set('rebuild');
        const identity = ++this.identity;
        try {
            await this.editor.rebuildWorldCanopy(world, cell);
            if (this.isCurrent(identity, world, generation)) await this.load(world, generation);
        } catch (error) {
            if (this.isCurrent(identity, world, generation)) this.showError(error);
        } finally {
            if (this.isCurrent(identity, world, generation)) this.pending.set(null);
        }
    }

    private async load(world: SceneId, generation: number): Promise<void> {
        const identity = ++this.identity;
        this.pending.set('status');
        this.error.set(null);
        try {
            const statuses = await this.editor.worldCanopies(world);
            if (this.isCurrent(identity, world, generation)) this.statuses.set(statuses);
        } catch (error) {
            if (this.isCurrent(identity, world, generation)) this.showError(error);
        } finally {
            if (this.isCurrent(identity, world, generation)) this.pending.set(null);
        }
    }

    private showError(error: unknown): void {
        this.error.set(error instanceof Error ? error.message : String(error));
    }

    private isCurrent(identity: number, world: SceneId, generation: number): boolean {
        return !this.destroy.destroyed && this.identity === identity && this.worldId() === world &&
            this.editor.workspaceGeneration() === generation;
    }
}
