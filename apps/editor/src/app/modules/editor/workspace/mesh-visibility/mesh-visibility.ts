import {DecimalField} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {applyEach, form, FormField, maxLength} from '@angular/forms/signals';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import {MAX_AUTHORING_NUMBER_LENGTH, parseF32} from '../../../../core/editor/authoring-number';
import {EditorService} from '../../../../core/editor/editor.service';
import type {MeshVisibilitySettings, VisibilityMesh} from '../../../../core/editor/mesh-visibility.models';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {SceneEditingService} from '../scene-editing.service';
import {importLodChains, lodVariants, maximumLodImportBytes, maximumLodLevels, maximumVisibilityEntries, meshKey} from './lod-chains';

const emptySettings: MeshVisibilitySettings = {};
interface VisibilityDraft {
    readonly occluder: boolean;
    readonly levels: readonly {readonly key: string; readonly height: string}[];
}

interface MeshOption extends SearchPickerOption {
    readonly mesh: VisibilityMesh;
}

@Component({
    selector: 'editor-mesh-visibility',
    imports: [DecimalField, EditorSearchPicker, FormField],
    templateUrl: './mesh-visibility.html',
    styleUrl: './mesh-visibility.scss',
})
export class MeshVisibility {
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly generation = this.editor.workspaceGeneration;
    private readonly baseline = computed(() => {
        const settings = this.editor.snapshot()?.project.visibility ?? emptySettings;
        return {generation: this.generation(), settings, signature: JSON.stringify(settings)};
    }, {equal: (a, b) => a.generation === b.generation && a.signature === b.signature});
    private readonly meshOptions = computed<readonly MeshOption[]>(() => (this.editor.modelAssets() ?? []).flatMap(asset => {
        const model = asset.asset_id;
        if ((asset.kind && asset.kind !== 'model') || !validCatalogAssetId(model)) return [];
        return (asset.meshes ?? []).filter(mesh => validCatalogAssetId(mesh.id)).map(mesh => {
            const reference = {model, mesh: mesh.id};
            return {id: meshKey(reference), label: `${asset.name} / ${mesh.name}`, description: asset.path, mesh: reference};
        });
    }));
    private readonly meshByKey = computed(() => new Map(this.meshOptions().map(option => [option.id, option.mesh])));
    protected readonly baseOptions = computed(() => {
        const {mesh_lods, occluders} = this.baseline().settings;
        const configured = new Map<string, VisibilityMesh>();
        for (const mesh of [...(mesh_lods ?? []).map(chain => chain.base), ...(occluders ?? [])]) {
            configured.set(meshKey(mesh), mesh);
        }
        const choices = this.meshOptions().map(option => configured.has(option.id)
            ? {...option, description: `${option.description} · Configured`} : option);
        for (const [id, mesh] of configured) {
            if (!this.meshByKey().has(id)) {
                choices.unshift({id, mesh, label: `Unavailable mesh ${mesh.mesh}`, description: 'Remove or repair its visibility settings'});
            }
        }
        return choices;
    });
    private readonly selection = linkedSignal({source: this.generation, computation: (): string | null => null});
    protected readonly base = this.selection.asReadonly();
    protected readonly variantOptions = computed(() => this.meshOptions().filter(mesh => mesh.id !== this.base()));
    private readonly saved = computed(() => {
        const base = this.base();
        const {mesh_lods, occluders} = this.baseline().settings;
        const chain = mesh_lods?.find(chain => meshKey(chain.base) === base);
        const occluder = occluders?.find(mesh => meshKey(mesh) === base);
        const value: VisibilityDraft = {
            occluder: occluder !== undefined,
            levels: chain?.variants.map(variant => ({key: meshKey(variant.source), height: String(variant.below_height_px)})) ?? [],
        };
        return {value, mesh: chain?.base ?? occluder};
    });
    private readonly draft = linkedSignal(() => this.saved().value);
    protected readonly fields = form(this.draft, path => {
        applyEach(path.levels, level => maxLength(level.height, MAX_AUTHORING_NUMBER_LENGTH));
    });
    protected readonly levels = computed(() => this.draft().levels);
    protected readonly changed = computed(() => JSON.stringify(this.draft()) !== JSON.stringify(this.saved().value));
    private readonly pending = signal(false);
    protected readonly loading = linkedSignal({source: this.generation, computation: () => false});
    protected readonly loadError = linkedSignal({source: this.generation, computation: (): string | null => null});
    protected readonly feedback = linkedSignal({source: this.selection, computation: (): string | null => null});
    protected readonly failure = linkedSignal({source: this.selection, computation: (): string | null => null});
    protected readonly available = computed(() => this.editable() && !this.pending());
    protected readonly canEditBase = computed(() => this.available() && this.base() !== null);
    protected readonly canAdd = computed(() => this.canEditBase() && this.levels().length < maximumLodLevels);
    protected readonly catalogEmpty = computed(() => this.editor.modelAssets() !== null && !this.baseOptions().length);
    private readonly checked = computed(() => {
        try {
            return {value: this.nextSettings(), error: null};
        } catch (error) {
            return {value: null, error: message(error)};
        }
    });
    protected readonly draftError = computed(() => this.changed() ? this.checked().error : null);
    protected readonly canApply = computed(() => this.canEditBase() && this.changed() && this.checked().value !== null);
    private readonly lodImportDraft = linkedSignal({source: this.generation, computation: () => ({json: ''})});
    protected readonly lodImportFields = form(this.lodImportDraft, path => {
        maxLength(path.json, maximumLodImportBytes + 1);
    });
    protected readonly hasLodImportDraft = computed(() => this.lodImportDraft().json.length > 0);
    private readonly lodImport = computed(() => {
        if (!this.hasLodImportDraft()) return {value: null, error: null};
        try {
            return {value: importLodChains(this.lodImportDraft().json, this.baseline().settings, this.meshByKey()), error: null};
        } catch (error) {
            return {value: null, error: message(error)};
        }
    });
    protected readonly lodImportError = computed(() => this.lodImport().error);
    protected readonly lodImportCount = computed(() => this.lodImport().value?.count ?? 0);
    protected readonly canApplyLodImport = computed(() => this.available() && !this.changed() && this.lodImportCount() > 0);

    protected async loadCatalog(open: boolean): Promise<void> {
        if (!open || this.loading()) return;
        const generation = this.generation();
        const current = () => !this.lifetime.destroyed && generation === this.generation();
        this.loading.set(true);
        this.loadError.set(null);
        try {
            await this.editor.assets();
        } catch (error) {
            if (current()) this.loadError.set(message(error));
        } finally {
            if (current()) this.loading.set(false);
        }
    }

    protected choose(id: string): void {
        if (this.available() && !this.changed() && this.baseOptions().some(option => option.id === id)) this.selection.set(id);
    }

    protected setSource(index: number, key: string): void {
        if (!this.canEditBase() || !this.variantOptions().some(option => option.id === key)) return;
        this.draft.update(draft => ({...draft, levels: draft.levels.map((level, position) =>
            position === index ? {...level, key} : level)}));
    }

    protected addLevel(): void {
        if (!this.canAdd()) return;
        this.draft.update(draft => ({...draft, levels: [...draft.levels, {key: '', height: ['128', '64', '32'][draft.levels.length]}]}));
    }

    protected removeLevel(): void {
        if (this.canEditBase()) this.draft.update(draft => ({...draft, levels: draft.levels.slice(0, -1)}));
    }

    protected discard(): void {
        if (!this.available()) return;
        this.draft.set(this.saved().value);
        this.failure.set(null);
        this.feedback.set(null);
    }

    protected async apply(): Promise<void> {
        const value = this.checked().value;
        if (!this.canApply() || !value) return;
        await this.commitVisibility(() => value, () => 'Mesh visibility applied. Use Save All to write it to the project.');
    }

    protected discardLodImport(): void {
        if (!this.available()) return;
        this.lodImportDraft.set({json: ''});
        this.failure.set(null);
        this.feedback.set(null);
    }

    protected async applyLodImport(): Promise<void> {
        const value = this.lodImport().value;
        if (!this.canApplyLodImport() || !value) return;
        await this.commitVisibility(() => {
            if (this.changed() || this.lodImport().value !== value) {
                throw new Error('The LOD draft or catalog changed. Review the import and try again.');
            }
            return value.settings;
        }, () => {
            this.lodImportDraft.set({json: ''});
            return `Applied ${value.count} LOD ${value.count === 1 ? 'chain' : 'chains'}. Use Save All to write the changes to the project.`;
        });
    }

    private async commitVisibility(resolveSettings: () => MeshVisibilitySettings, appliedMessage: () => string): Promise<void> {
        const baseline = this.baseline();
        const current = () => !this.lifetime.destroyed && baseline.generation === this.generation();
        this.pending.set(true);
        this.failure.set(null);
        this.feedback.set(null);
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            if (!current() || snapshot?.mode !== 'edit') return;
            if (this.baseline() !== baseline) throw new Error('Mesh visibility changed. Review the latest settings and try again.');
            await this.editor.execute({type: 'set_project', project: {...snapshot.project, visibility: resolveSettings()}},
                baseline.generation, snapshot.revision);
            if (current()) this.feedback.set(appliedMessage());
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && current()) this.failure.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await commit();
        } catch (error) {
            if (current()) this.failure.set(message(error));
        } finally {
            if (!this.lifetime.destroyed) this.pending.set(false);
        }
    }

    private nextSettings(): MeshVisibilitySettings | null {
        const key = this.base();
        if (!key) return null;
        const {mesh_lods, occluders} = this.baseline().settings;
        const chains = (mesh_lods ?? []).filter(chain => meshKey(chain.base) !== key);
        const meshes = (occluders ?? []).filter(mesh => meshKey(mesh) !== key);
        const draft = this.draft();
        if (!draft.levels.length && !draft.occluder) return {mesh_lods: chains, occluders: meshes};
        const base = this.meshByKey().get(key);
        if (!base) throw new Error('The base mesh is unavailable. Remove its LOD levels and clear its occluder setting to repair the project.');
        const levels = draft.levels.map(level => ({key: level.key, height: parseF32(level.height)}));
        const variants = lodVariants(key, levels, this.meshByKey());
        if (variants.length) chains.push({base, variants});
        if (draft.occluder) meshes.push(base);
        if (chains.length > maximumVisibilityEntries || meshes.length > maximumVisibilityEntries) {
            throw new Error('A project supports up to 128 LOD chains and 128 occluder meshes.');
        }
        return {mesh_lods: chains, occluders: meshes};
    }
}

function message(error: unknown): string {
    return error instanceof Error ? error.message : String(error);
}
