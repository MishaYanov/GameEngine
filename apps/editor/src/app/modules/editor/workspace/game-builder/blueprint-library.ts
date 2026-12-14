import {Component, computed, effect, inject, input, linkedSignal, output, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {labels, presets, recipe, remapAsset, type Blueprint, type BlueprintSummary,
    type BuilderDraft, type Dependency} from './game-builder.models';

@Component({
    selector: 'editor-blueprint-library',
    templateUrl: './blueprint-library.html',
    styleUrls: ['./builder-fields.scss', './blueprint-library.scss'],
})
export class BlueprintLibrary {
    readonly draft = input.required<BuilderDraft>();
    readonly active = input(false);
    readonly changed = output<BuilderDraft>();
    readonly configure = output<void>();
    readonly capture = output<void>();
    protected readonly editor = inject(EditorService);
    protected readonly labels = labels;
    protected readonly presets = presets;
    private readonly context = computed(() => this.editor.workspaceGeneration() + ':' + this.editor.snapshot()?.active_scene_id);
    private readonly library = linkedSignal<BlueprintSummary[]>(() => { this.context(); return []; });
    protected readonly name = linkedSignal(() => { this.context(); return ''; });
    protected readonly description = linkedSignal(() => { this.context(); return ''; });
    protected readonly tags = linkedSignal(() => { this.context(); return ''; });
    protected readonly search = signal('');
    protected readonly current = linkedSignal<Blueprint | null>(() => { this.context(); return null; });
    protected readonly missing = linkedSignal<Dependency[]>(() => this.current()?.dependencies.filter(item => item.missing) ?? []);
    protected readonly pending = signal(false);
    protected readonly error = linkedSignal(() => { this.context(); return ''; });
    protected readonly message = linkedSignal(() => { this.context(); return ''; });
    protected readonly results = computed(() => {
        const query = this.search().trim().toLowerCase();
        return this.library().filter(item => [item.name, item.description, ...item.tags].join(' ').toLowerCase().includes(query))
            .map(item => ({...item, thumbnail: sketchThumbnail(item)}));
    });
    protected readonly models = computed(() => this.editor.modelAssets()?.filter(item => !item.kind || item.kind === 'model') ?? []);
    protected readonly maps = computed(() => this.editor.catalogueFiles().filter(item => item.kind === 'input_actions' && item.asset_id));
    protected readonly canSave = computed(() => this.name().trim() && this.draft().steps.length > 0);

    constructor() {
        effect(() => {
            this.context();
            if (this.active()) untracked(() => this.refresh());
        });
    }

    protected refresh(): void {
        void this.run(async current => {
            const result = await this.editor.gameBuilder<BlueprintSummary[]>('blueprints', {});
            if (current()) this.library.set(result);
        });
    }

    protected load(id?: string): void {
        void this.run(async current => {
            const entry = await this.editor.gameBuilder<Blueprint | null>(
                id ? 'read_blueprint' : 'import_blueprint', id ? {id} : {});
            if (!entry || !current()) return;
            this.setSource(entry);
            this.changed.emit({...entry.draft, replace_map: false});
            this.message.set('Loaded into Setup. Review the selected steps before applying.');
        });
    }

    protected save(update: boolean): void {
        const source = this.current();
        if (!this.canSave() || (update && !source?.id)) return;
        const data = {
            ...(update && source ? {id: source.id, expected_hash: source.hash} : {}),
            name: this.name().trim(), description: this.description().trim(),
            tags: this.tags().split(',').map(tag => tag.trim()).filter(Boolean),
            draft: {...recipe(this.draft()), replace_map: false},
        };
        void this.run(async current => {
            const entry = await this.editor.gameBuilder<Blueprint>('save_blueprint', data);
            if (!current()) return;
            this.setSource(entry);
            const {id, name, description, tags, hash, draft} = entry;
            this.library.update(list => [{id, name, description, tags, hash, steps: draft.steps, preset: draft.preset, grid: draft.grid},
                ...list.filter(item => item.id !== entry.id)]);
            this.search.set('');
            this.message.set(update ? 'Blueprint updated.' : 'Saved to the project library.');
        });
    }

    protected export(id: string): void {
        void this.run(async current => {
            const saved = await this.editor.gameBuilder<boolean>('export_blueprint', {id});
            if (saved && current()) this.message.set('Blueprint exported.');
        });
    }

    protected reconnect(dep: Dependency, value: string): void {
        if (!value) return;
        if (dep.kind === 'input_actions') {
            this.changed.emit({...this.draft(), input_asset: value === 'default' ? null : value});
        } else {
            const model = this.models().find(file => file.path === value);
            if (!model) return;
            this.changed.emit(remapAsset(this.draft(), dep, model));
        }
        this.missing.update(list => list.filter(item => item !== dep));
    }

    private setSource(entry: Blueprint): void {
        this.current.set(entry);
        this.name.set(entry.name);
        this.tags.set(entry.tags.join(', '));
        this.description.set(entry.description);
    }

    private async run(work: (current: () => boolean) => Promise<void>): Promise<void> {
        if (this.pending()) return;
        const context = this.context();
        const current = () => context === this.context();
        this.pending.set(true);
        this.message.set('');
        this.error.set('');
        try {
            await work(current);
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.pending.set(false);
            if (!current() && this.active()) this.refresh();
        }
    }
}

/** A single path of horizontal runs keeps the library independent of the number of map cells. */
function sketchThumbnail(item: BlueprintSummary): string {
    const grid = item.grid;
    if (item.preset !== 'sketch' || !grid?.length || !grid[0].length) return '';
    const x = 32 / grid[0].length;
    const z = 26 / grid.length;
    return grid.flatMap((row, r) => [...row.matchAll(/[^.]+/g)].map(run =>
        'M' + (2 + run.index * x) + ' ' + (2 + r * z) + 'h' + run[0].length * x + 'v' + z + 'h-' + run[0].length * x + 'Z'
    )).join('');
}
