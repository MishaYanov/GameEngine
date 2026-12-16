import {Component, computed, DestroyRef, effect, inject, input, output, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {GraphDocument} from '../../../../shared/components/graph/graph.models';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import {materialFloat} from '../../../../core/editor/material-float.models';
import {type MaterialAsset, type MaterialRecord, MATERIAL_SUFFIX} from '../../../../core/editor/material-assets.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {MaterialDefinitionDialog, type MaterialEdit} from './material-definition-dialog';
import {MaterialValueFields} from './material-value-fields';
import {
    type BindingDraft, MASK_HINT, MASK_PRESETS, matchingParameter, type ParameterDraft, parameterDrafts,
    REFLECTION_HINT, REFLECTION_PRESETS, STANDARD_SURFACE, surfacePreset,
} from './material-draft';

@Component({
    selector: 'editor-material-binding-fields',
    imports: [EditorSearchPicker, MaterialDefinitionDialog, MaterialValueFields],
    templateUrl: './material-binding-fields.html',
    styleUrl: './material-fields.scss',
})
export class MaterialBindingFields {
    readonly binding = input.required<BindingDraft>();
    readonly contextKey = input.required<string>();
    readonly localSaturation = input(false);
    readonly legacyGraph = input<GraphDocument>();
    readonly disabled = input(false);
    readonly changed = output<BindingDraft>();
    private readonly editor = inject(EditorService);
    private readonly lifetime = inject(DestroyRef);
    private readonly catalog = signal<readonly MaterialAsset[]>([]);
    private readonly assetId = computed(() => this.binding().assetId);
    private readonly scope = computed(() => JSON.stringify([this.editor.workspaceGeneration(), this.contextKey()]));
    private request = 0;
    private previousScope = '';
    protected readonly selected = signal<MaterialRecord | null>(null);
    protected readonly pending = signal(false);
    protected readonly error = signal<string | null>(null);
    protected readonly notice = signal('');
    protected readonly edit = signal<MaterialEdit | null>(null);
    protected readonly options = computed(() => this.catalog().map(asset => ({id: asset.id, label: asset.path})));
    protected readonly textures = computed(() => this.editor.catalogueFiles().flatMap(asset =>
        asset.kind === 'texture' && validCatalogAssetId(asset.asset_id)
            ? [{id: asset.asset_id, label: asset.name, description: asset.path}] : []));
    protected readonly rows = computed(() => {
        const defaults = parameterDrafts(this.selected()?.definition.parameters ?? {});
        const local = new Map(this.binding().overrides.map(row => [row.name, row]));
        return defaults.map(row => {
            const preset = surfacePreset(row);
            const summary = preset ? preset.fields.map((field, i) => field + ' ' + row.values[i]).join(', ') : row.values.join(', ');
            const label = preset?.label ?? materialFloat(row.name)?.label.toLowerCase() ?? row.name;
            return {...row, label, summary, override: local.get(row.name)};
        });
    });
    protected readonly maskHint = computed(() => MASK_PRESETS.some(preset =>
        this.rows().some(row => row.name === preset.name)) ? MASK_HINT : null);
    protected readonly reflectionHint = computed(() => REFLECTION_PRESETS.some(preset =>
        this.rows().some(row => row.name === preset.name)) ? REFLECTION_HINT : null);
    readonly problem = computed(() => {
        if (!this.assetId()) return null;
        const record = this.selected();
        if (record?.id !== this.assetId()) return this.pending() ? 'Loading material…' : 'Reload or clear the unavailable material.';
        const stale = this.binding().overrides.find(row => !matchingParameter(record.definition.parameters, row));
        return stale ? `The shared material no longer accepts ${stale.name}. Reset the overrides to continue.` : null;
    });

    constructor() {
        effect(() => {
            const context = this.scope();
            const id = this.assetId();
            untracked(() => {
                if (this.previousScope === context && this.selected()?.id === id) return;
                this.previousScope = context;
                this.dismiss();
                this.notice.set('');
                this.catalog.set([]);
                this.selected.set(null);
                void this.refresh(id);
            });
        });
    }

    protected async refresh(id = this.assetId()): Promise<void> {
        const request = ++this.request;
        const context = this.scope();
        const current = () => !this.lifetime.destroyed && request === this.request &&
            this.scope() === context && this.assetId() === id;
        this.pending.set(true);
        this.error.set(null);
        this.selected.set(null);
        try {
            const scope = await this.editor.authoringScope(this.editor.workspaceGeneration());
            if (!current()) return;
            const catalog = await this.editor.listMaterials(scope);
            if (!current()) return;
            this.catalog.set(catalog);
            if (!id) return;
            if (!catalog.some(asset => asset.id === id)) throw new Error('The assigned material is missing from the project.');
            const record = await this.editor.openMaterial(id, scope);
            if (record.id !== id) throw new Error('The editor returned a different material.');
            if (current()) this.selected.set(record);
        } catch (cause) {
            if (current()) this.error.set(cause instanceof Error ? cause.message : String(cause));
        } finally {
            if (current()) this.pending.set(false);
        }
    }

    protected choose(id: string): void {
        if (this.disabled() || this.pending() || this.assetId() === id ||
            (id && !this.catalog().some(material => material.id === id))) return;
        this.changed.emit({assetId: id, overrides: []});
    }

    protected override(row: ParameterDraft): void {
        if (this.disabled() || this.pending()) return;
        const {assetId, overrides} = this.binding();
        const next = {name: row.name, type: row.type, values: row.values};
        this.changed.emit({assetId, overrides: overrides.some(item => item.name === row.name)
            ? overrides.map(item => item.name === row.name ? next : item) : [...overrides, next]});
    }

    protected reset(name?: string): void {
        if (this.disabled() || this.pending()) return;
        this.changed.emit({assetId: this.assetId(), overrides: this.binding().overrides.filter(row => name && row.name !== name)});
    }

    protected begin(mode: 'create' | 'edit' | 'duplicate'): void {
        if (this.disabled() || this.pending()) return;
        const source = mode === 'create' ? null : this.selected();
        if (mode !== 'create' && !source) return;
        const existing = mode === 'edit' ? source : null;
        const base = source ? source.path.slice(0, -MATERIAL_SUFFIX.length) + '-copy' : 'new-material';
        let path = existing?.path ?? base + MATERIAL_SUFFIX;
        const paths = new Set(this.catalog().map(asset => asset.path.toLowerCase()));
        for (let i = 2; !existing && paths.has(path.toLowerCase()); i++) path = base + '-' + i + MATERIAL_SUFFIX;
        this.error.set(null);
        this.notice.set('');
        this.edit.set({existing, path, definition: source?.definition ?? STANDARD_SURFACE});
    }

    protected dismiss(): void {
        this.edit.set(null);
        this.error.set(null);
    }

    protected async save(change: MaterialEdit): Promise<void> {
        const edit = this.edit();
        if (!edit || this.pending() || this.disabled()) return;
        const request = ++this.request;
        const context = this.scope();
        const current = () => !this.lifetime.destroyed && request === this.request && this.scope() === context && this.edit() === edit;
        this.pending.set(true);
        this.error.set(null);
        try {
            const scope = await this.editor.authoringScope(this.editor.workspaceGeneration());
            if (!current()) return;
            const {existing, path, definition} = change;
            const record = await this.editor.saveMaterial(existing ? null : path, definition, existing, scope);
            if (!current()) return;
            if (existing && existing.id !== record.id) throw new Error('The editor saved a different material.');
            this.selected.set(record);
            this.catalog.update(items => [...items.filter(item => item.id !== record.id), record]
                .sort((a, b) => a.path.localeCompare(b.path)));
            this.pending.set(false);
            this.dismiss();
            if (!existing) this.changed.emit({assetId: record.id, overrides: []});
            this.notice.set('Material saved. Apply Component to keep mesh changes.');
        } catch (cause) {
            if (current()) {
                this.error.set(cause instanceof Error ? cause.message : String(cause));
                this.pending.set(false);
            }
        }
    }
}
