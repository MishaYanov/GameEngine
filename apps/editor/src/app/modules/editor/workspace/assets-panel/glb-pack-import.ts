import {afterNextRender, Component, computed, DestroyRef, effect, inject, Injector, input, linkedSignal, type Signal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {
    type GlbPackFileReview, type GlbPackPreset, type GlbPackReview, type GlbReimportResultRow, type GlbReimportReview,
    type GlbReimportReviewRow, type SavedGlbPackPreset, glbPackPresetProblem,
    MAX_SAVED_GLB_PACK_PRESETS, trimGlbPresetName, validGlbPackPresetName,
} from '../../../../core/editor/glb-pack-import.models';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {SceneEditingService} from '../scene-editing.service';

type Workspace = Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>;

const initialPreset: GlbPackPreset = {destination_folder: '', name_prefix: ''};
const emptyPresets: readonly SavedGlbPackPreset[] = [];

function sameSettings(first: GlbPackPreset, second: GlbPackPreset): boolean {
    return first.destination_folder === second.destination_folder && first.name_prefix === second.name_prefix;
}

@Component({
    selector: 'editor-glb-pack-import',
    imports: [EditorDialog, FormField],
    templateUrl: './glb-pack-import.html',
    styleUrl: './glb-pack-import.scss',
})
export class GlbPackImport {
    readonly available = input(false);
    readonly assetScope = input.required<Signal<WorkspaceAssetScope | null>>();
    readonly defaultFolder = input('');

    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly injector = inject(Injector);
    private readonly scope = computed(() => this.assetScope()());
    private readonly workspace = computed<Workspace | null>(() => {
        const scope = this.scope();
        return scope ? {workspaceGeneration: scope.workspaceGeneration, nativeGeneration: scope.nativeGeneration} : null;
    }, {equal: (a, b) => a?.workspaceGeneration === b?.workspaceGeneration && a?.nativeGeneration === b?.nativeGeneration});
    protected readonly open = signal(false);
    protected readonly reimporting = signal(false);
    protected readonly reimportResults = signal<readonly GlbReimportResultRow[] | null>(null);
    protected readonly retryId = signal<string | null>(null);
    protected readonly reimportStatuses: Readonly<Record<GlbReimportResultRow['status'], string>> = {
        reimported: 'Reimported', failed: 'Failed', skipped: 'Skipped',
    };
    protected readonly sources = linkedSignal({source: this.workspace, computation: (): readonly string[] => []});
    protected readonly preset = signal<GlbPackPreset>(initialPreset);
    protected readonly fields = form(this.preset);
    protected readonly supportsSavedPresets = computed(() => this.editor.capabilities?.()?.commands?.some(
        command => command.name === 'set_project',
    ) ?? false);
    protected readonly savedPresets = computed(() =>
        this.editor.snapshot()?.project?.static_glb_import_presets ?? emptyPresets);
    private readonly savedSignature = computed(() => JSON.stringify(this.savedPresets()));
    protected readonly selectedPreset = linkedSignal({source: this.workspace, computation: (): SavedGlbPackPreset | null => null});
    protected readonly liveSelectedPreset = computed(() => {
        const key = this.selectedPreset()?.name.toLowerCase();
        return this.savedPresets().find(saved => saved.name.toLowerCase() === key) ?? null;
    });
    protected readonly stalePreset = computed(() => {
        const selected = this.selectedPreset(), live = this.liveSelectedPreset();
        return selected !== null && (!live || live.name !== selected.name || !sameSettings(live, selected));
    });
    private readonly presetName = signal({name: ''});
    protected readonly nameFields = form(this.presetName);
    private readonly name = computed(() => trimGlbPresetName(this.presetName().name));
    protected readonly presetNameProblem = computed(() => {
        const name = this.name(), selected = this.selectedPreset();
        if (!selected && this.savedPresets().length >= MAX_SAVED_GLB_PACK_PRESETS) return 'The project already has 32 saved presets.';
        if (!name) return this.presetName().name ? 'Enter a visible preset name.' : null;
        if (!validGlbPackPresetName(name)) return 'Use a visible preset name up to 64 characters.';
        if (this.savedPresets().some(saved => saved.name !== selected?.name && saved.name.toLowerCase() === name.toLowerCase())) {
            return 'A project preset already uses that name.';
        }
        return null;
    });
    private readonly canManagePresets = computed(() =>
        this.open() && !this.reimporting() && this.available() && this.supportsSavedPresets() &&
        !this.busy() && !this.stalePreset());
    protected readonly canSavePreset = computed(() => {
        const selected = this.selectedPreset();
        return this.canManagePresets() && !!this.name() && !this.presetNameProblem() && !this.problem() &&
            (!selected || selected.name !== this.name() || !sameSettings(selected, this.preset()));
    });
    protected readonly canRemovePreset = computed(() => this.canManagePresets() && !!this.selectedPreset());
    protected readonly pending = signal<'choose' | 'review' | 'apply' | 'preset' | null>(null);
    readonly busy = computed(() => this.pending() !== null);
    protected readonly status = linkedSignal({source: this.workspace, computation: (): string | null => null});
    protected readonly error = linkedSignal({source: this.workspace, computation: (): string | null => null});
    protected readonly review = linkedSignal({
        source: () => ({open: this.open(), sources: this.sources(), reimporting: this.reimporting(),
            preset: this.preset(), name: this.presetName(), saved: this.savedSignature(), revision: this.scope()?.revision}),
        computation: (): GlbPackReview | GlbReimportReview | null => null,
    });
    protected readonly problem = computed(() => glbPackPresetProblem(this.preset()));
    protected readonly canReview = computed(() => this.open() && this.available() && !this.busy() &&
        this.sources().length > 0 && this.scope() !== null &&
        (this.reimporting() ? !this.reimportResults() || !!this.retryId() : !this.problem() && !this.stalePreset()));
    protected readonly canApply = computed(() => this.canReview() && !!this.review()?.review_id);
    protected readonly progress = computed(() => {
        switch (this.pending()) {
            case 'choose': return 'Choosing GLB files…';
            case 'review': return 'Reviewing GLB files…';
            case 'apply': return this.reimporting() ? 'Reimporting GLB pack…' : 'Importing GLB pack…';
            case 'preset': return 'Applying project preset changes…';
            default: return null;
        }
    });
    private opener: HTMLButtonElement | undefined;

    constructor() {
        effect(() => {
            this.workspace();
            this.open.set(false);
        });
        effect(() => {
            if (this.editor.playing()) this.open.set(false);
        });
    }

    async chooseFiles(opener: HTMLButtonElement, reimport = false): Promise<void> {
        const workspace = this.workspace();
        if (!workspace || !this.available() || this.busy() || this.open()) return;
        this.opener = opener;
        this.reimporting.set(reimport);
        this.reimportResults.set(null);
        this.retryId.set(null);
        this.pending.set('choose');
        this.clearFeedback();
        try {
            const files = await this.editor.chooseExternalGlbPack(workspace);
            if (!this.current(workspace) || !files) return;
            this.sources.set(files.map(file => file.split(/[\\/]/).at(-1) ?? file));
            this.fields().reset({...initialPreset, destination_folder: this.defaultFolder()});
            this.selectedPreset.set(null);
            this.nameFields().reset({name: ''});
            this.open.set(true);
        } catch (error) {
            if (this.current(workspace)) this.report(error);
        } finally {
            if (!this.lifetime.destroyed) {
                this.pending.set(null);
                if (!this.open() && this.current(workspace)) this.restoreFocus();
            }
        }
    }

    protected choosePreset(name: string): void {
        if (!this.open() || this.reimporting() || !this.available() || this.busy()) return;
        const saved = this.savedPresets().find(preset => preset.name === name);
        if (name && !saved) return;
        this.selectedPreset.set(saved ?? null);
        this.nameFields().reset({name: saved?.name ?? ''});
        if (saved) {
            const {destination_folder, name_prefix} = saved;
            // Reset the bound inputs even when a draft edit and reselection happen before Angular renders.
            this.fields().reset({destination_folder, name_prefix});
        }
        this.review.set(null);
        this.clearFeedback();
    }

    protected async savePreset(): Promise<void> {
        if (this.canSavePreset()) await this.changeSavedPreset({name: this.name(), ...this.preset()});
    }

    protected async removePreset(): Promise<void> {
        if (this.canRemovePreset()) await this.changeSavedPreset(null);
    }

    private async changeSavedPreset(replacement: SavedGlbPackPreset | null): Promise<void> {
        const selected = this.selectedPreset(), signature = this.savedSignature();
        this.review.set(null);
        await this.run('preset', async workspace => {
            const snapshot = this.editor.snapshot(), scope = this.scope();
            if (!snapshot || !scope || snapshot.mode !== 'edit' || snapshot.transaction) return;
            if (this.savedSignature() !== signature || this.selectedPreset() !== selected) {
                throw new Error('The project presets changed. Reload the current preset and try again.');
            }
            const saved = snapshot.project.static_glb_import_presets ?? emptyPresets;
            const presets = selected ? saved.flatMap(preset => preset.name === selected.name ?
                (replacement ? [replacement] : []) : [preset]) : [...saved, ...(replacement ? [replacement] : [])];
            await this.editor.execute({
                type: 'set_project', project: {...snapshot.project, static_glb_import_presets: presets},
            }, workspace.workspaceGeneration, scope.revision);
            if (!this.current(workspace) || !this.open()) return;
            this.selectedPreset.set(replacement);
            this.nameFields().reset({name: replacement?.name ?? ''});
            this.status.set(replacement ? 'Preset saved to the project. Use Save All to keep it.' :
                'Preset removed from the project. Use Save All to keep the change.');
        });
    }

    protected async reviewPack(): Promise<void> {
        if (!this.canReview()) return;
        const reimporting = this.reimporting(), preset = this.preset();
        this.review.set(null);
        await this.run('review', async workspace => {
            const scope = this.scope();
            if (!scope) return;
            const retryId = this.retryId();
            const result = reimporting ? await (retryId ? this.editor.reviewGlbReimports(scope, retryId)
                : this.editor.reviewGlbReimports(scope)) : await this.editor.reviewExternalGlbPack(preset, scope);
            if (!this.current(workspace) || !this.open()) return;
            if (this.scope()?.revision !== scope.revision || this.preset() !== preset) {
                throw new Error('The workspace or preset changed. Review the pack again.');
            }
            this.review.set(result);
        });
    }

    protected reviewLabel(file: GlbPackFileReview | GlbReimportReviewRow): string {
        if (file.error) return file.error;
        if (!('mesh_count' in file)) return 'Ready';
        return 'Ready · ' + file.mesh_count + (file.mesh_count === 1 ? ' mesh' : ' meshes');
    }

    protected async applyPack(): Promise<void> {
        const reviewed = this.review();
        const reviewId = reviewed?.review_id;
        if (!this.canApply() || !reviewId) return;
        // A picker, preset, or workspace revision change must require a new review.
        this.review.set(null);
        const approvedRevision = this.scope()?.revision, reimporting = this.reimporting();
        await this.run('apply', async workspace => {
            const scope = this.scope();
            if (!scope || scope.revision !== approvedRevision) {
                throw new Error('The workspace changed. Review the pack again.');
            }
            const summary = reimporting
                ? await this.applyReimports(reviewId, scope, workspace)
                : await this.applyImports(reviewId, scope, workspace);
            if (summary === null) return;
            this.status.set(summary);
            try {
                await this.editor.assets(true);
            } catch {
                if (this.current(workspace)) this.status.set(summary + ' Reopen Assets to refresh the list.');
            }
        });
    }

    private async applyImports(reviewId: string, scope: WorkspaceAssetScope, workspace: Workspace): Promise<string | null> {
        const result = await this.editor.importExternalGlbPack(reviewId, scope);
        if (!this.current(workspace)) return null;
        this.open.set(false);
        const count = result.assets.length;
        return count === 1 ? 'Imported 1 GLB model.' : 'Imported ' + count + ' GLB models.';
    }

    private async applyReimports(reviewId: string, scope: WorkspaceAssetScope, workspace: Workspace): Promise<string | null> {
        const result = await this.editor.applyGlbReimports(reviewId, scope);
        if (!this.current(workspace)) return null;
        const previous = this.reimportResults() ?? [];
        const byAsset = new Map(previous.map(row => [row.asset_id, row]));
        for (const row of result.results) byAsset.set(row.asset_id, row);
        const outcomes = [...byAsset.values()];
        this.reimportResults.set(outcomes);
        this.retryId.set(result.retry_id);
        const updated = outcomes.filter(row => row.status === 'reimported').length;
        const summary = 'Reimported ' + updated + ' of ' + outcomes.length + ' GLB models.';
        return result.retry_id ? summary + ' Review the failed and skipped files to continue.' : summary;
    }

    protected restoreFocus(): void {
        const opener = this.opener;
        if (!opener || this.lifetime.destroyed) return;
        this.opener = undefined;
        afterNextRender(() => {
            if (!this.open() && opener.isConnected) opener.focus({preventScroll: true});
        }, {injector: this.injector});
    }

    private async run(action: 'review' | 'apply' | 'preset', operation: (workspace: Workspace) => Promise<void>): Promise<void> {
        const workspace = this.workspace();
        if (!workspace) return;
        this.pending.set(action);
        this.clearFeedback();
        const guarded = async () => { if (this.current(workspace) && this.open()) await operation(workspace); };
        try {
            if (this.editing) {
                const applied = await this.editing.withCommittedEdit(guarded);
                if (!applied && this.current(workspace) && this.open()) {
                    this.report(this.editing.error() ?? 'Finish the current edit and try again.');
                }
            } else await guarded();
        } catch (error) {
            if (this.current(workspace) && this.open()) this.report(error);
        } finally {
            if (!this.lifetime.destroyed) this.pending.set(null);
        }
    }

    private current(workspace: Workspace): boolean {
        return !this.lifetime.destroyed && this.workspace() === workspace && !this.editor.playing();
    }

    private clearFeedback(): void {
        this.status.set(null);
        this.error.set(null);
    }

    private report(error: unknown): void {
        this.error.set(error instanceof Error ? error.message : String(error));
    }
}
