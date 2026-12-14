import {Component, computed, effect, inject, input, linkedSignal, output, Service, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../../core/editor/editor.service';
import type {Library, WorldFile} from '../../world-builder/world-builder.models';
import {labels, type Step} from '../game-builder.models';
import {
    type DesignDocument, type DesignLibrary, type DesignProposal, type DesignReport, type DesignSummary, type DesignTask,
    type DocumentKind, previewLines, replaceSection, scaffold, sections, taskBrief, updateTask
} from './design-markdown';

const emptyLibrary = (): DesignLibrary => ({documents: [], templates: []});

/** The drawer can be temporarily removed while using the inspector. Never reuse its draft across projects. */
@Service()
export class DesignDraft {
    private readonly generation = inject(EditorService).workspaceGeneration;
    readonly library = linkedSignal({source: this.generation, computation: emptyLibrary});
    readonly saved = linkedSignal({source: this.generation, computation: (): DesignDocument | null => null});
    readonly document = linkedSignal({source: this.generation, computation: (): DesignDocument | null => null});
    readonly dirty = computed(() => {
        const saved = this.saved();
        const draft = this.document();
        return !!draft && (!saved || saved.hash !== draft.hash || saved.markdown !== draft.markdown ||
            saved.kind !== draft.kind || saved.id !== draft.id);
    });

    // A task can finish after the user has returned to Design and started typing.
    // Keep those edits, but never show the old sharing grant on the new revision.
    taskCompleted(updated: DesignDocument, expectedHash: string): void {
        const matches = (item: DesignSummary | null) => item?.id === updated.id && item.hash === expectedHash;
        this.library.update(value => ({
            ...value, documents: value.documents.map(item => matches(item) ? updated : item),
        }));
        if (!matches(this.saved())) return;
        const draft = this.document();
        const dirty = this.dirty();
        this.saved.set(updated);
        if (!dirty) this.document.set(updated);
        else if (draft && matches(draft)) this.document.set({...draft, shared: false});
    }
}

@Component({
    selector: 'editor-design-workspace',
    templateUrl: './design-workspace.html',
    styleUrl: './design-workspace.scss',
})
export class DesignWorkspace {
    readonly proposal = input<DesignProposal | null>(null);
    readonly proposalReviewed = output<void>();
    readonly setupRequested = output<Step>();
    protected readonly labels = labels;
    private readonly editor = inject(EditorService);
    private readonly state = inject(DesignDraft);
    readonly dirty = this.state.dirty;
    protected readonly draft = this.state.document;
    protected readonly saved = this.state.saved;
    protected readonly library = this.state.library;
    protected readonly busy = signal(false);
    protected readonly error = signal('');
    protected readonly message = signal('');
    protected readonly discardPrompt = signal(false);
    protected readonly kind = signal<DocumentKind>('game');
    protected readonly view = signal<'guided' | 'markdown' | 'preview' | 'tasks'>('guided');
    protected readonly sectionIndex = signal(0);
    protected readonly selected = signal('');
    protected readonly requirements = signal('');
    protected readonly acceptance = signal('');
    protected readonly priority = signal('normal');
    protected readonly after = signal('');
    protected readonly proposalBase = linkedSignal({source: this.proposal, computation: (): DesignDocument | null => null});
    protected readonly template = computed(() => this.library().templates.find(template => template.kind === this.kind()));
    protected readonly sections = computed(() => sections(this.draft()?.markdown ?? ''));
    protected readonly section = computed(() => this.sections()[this.sectionIndex()]);
    protected readonly missingSections = computed(() => this.library().templates
        .find(template => template.kind === this.draft()?.kind)?.headings.filter(name =>
            !this.sections().some(item => item.name.toLowerCase() === name.toLowerCase())) ?? []);
    protected readonly preview = computed(() => previewLines(this.draft()?.markdown ?? ''));
    protected readonly title = computed(() => this.draft()?.markdown.match(/^# (.*)$/m)?.[1] ?? '');
    protected readonly conflict = computed(() => !!this.saved() && this.saved()?.hash !== this.draft()?.hash);
    protected readonly canSave = computed(() => !this.conflict() && !!this.draft()?.markdown.trim() &&
        /^[a-zA-Z0-9_-]{1,64}$/.test(this.draft()?.id ?? '') && this.dirty());
    private readonly validation = signal<{
        source: DesignDocument; result: DesignReport; scene: string | undefined; assets: number;
    } | null>(null);
    protected readonly report = computed(() => {
        const checked = this.validation();
        return checked && checked.source === this.draft() && checked.result.revision === this.editor.snapshot()?.revision &&
            checked.scene === this.editor.snapshot()?.active_scene_id && checked.assets === this.editor.assetCatalogVersion()
            ? checked.result : null;
    });

    protected readonly worlds = linkedSignal<Library | null>(() => { this.editor.workspaceGeneration(); return null; });
    private readonly world = linkedSignal<WorldFile | null>(() => { this.worlds(); return null; });
    protected readonly targets = computed(() => {
        const snapshot = this.editor.snapshot();
        const objects = snapshot?.document?.entities ?? [];
        const selection = new Set(snapshot?.selection ?? []);
        const first = objects.filter(item => selection.has(item.key));
        const visible = first.concat(objects.filter(item => !selection.has(item.key)).slice(0, 100));
        const files = [...(this.editor.modelAssets() ?? []), ...this.editor.catalogueFiles()];
        return [
            {label: 'Quick setup', items: ['player', 'camera', 'input', 'spawn', 'map', 'lighting',
                'character', 'animation', 'animator', 'npc', 'objective', 'supplies', 'navigation', 'terrain', 'environment', 'audio', 'ui', 'physics', 'gameplay']
                .map(step => ({label: step, value: 'setup:' + step}))},
            {label: 'Gameplay checks', items: ['Player', 'Camera', 'Spawn', 'Movement', 'Ground', 'Jump',
                'NPC movement', 'Key and door', 'Supply pickup', 'Restart', 'Expedition']
                .map(label => ({label, value: 'check:' + label.toLowerCase().replaceAll(' ', '-')}))},
            {label: 'Active scene bindings', items: Object.keys(snapshot?.document?.bindings ?? {}).sort()
                .map(label => ({label, value: 'binding:' + label}))},
            {label: 'Scenes', items: (snapshot?.scenes ?? []).map(scene => ({label: scene.id, value: 'scene:' + scene.id}))},
            {label: 'Active scene · selection first', items: visible.map(item => ({
                label: item.name + ' · ' + item.key, value: 'entity:' + snapshot?.active_scene_id + '/' + item.key,
            }))},
            {label: 'Assets', items: files.filter(file => file.asset_id).slice(0, 200).map(file => ({
                label: file.name, value: 'asset:' + file.asset_id,
            }))},
            {label: 'Documents', items: this.library().documents.map(doc => ({label: doc.title, value: 'doc:' + doc.id}))},
            {label: 'Saved buckets', items: this.worlds()?.buckets.map(b => ({label: b.name, value: 'bucket:' + b.id})) ?? []},
            {label: 'World buckets', items: this.world()?.recipe.buckets.map(b => ({
                label: b.name, value: 'bucket:' + this.world()!.recipe.id + '/' + b.id,
            })) ?? []},
            {label: 'World layers', items: this.world()?.recipe.layers.map(l => ({
                label: l.name, value: 'layer:' + this.world()!.recipe.id + '/' + l.id,
            })) ?? []},
            {label: 'Drawings', items: this.world()?.recipe.drawings.map(d => ({
                label: d.kind + ' · ' + d.id, value: 'drawing:' + this.world()!.recipe.id + '/' + d.id,
            })) ?? []},
        ];
    });

    constructor() {
        effect(() => {
            this.editor.workspaceGeneration();
            untracked(() => {
                this.busy.set(false);
                this.message.set('');
                this.error.set('');
                this.proposalBase.set(null);
                this.resetTools();
                void this.refresh();
            });
        });
    }

    canLeaveProject(): boolean {
        if (!this.busy() && !this.dirty()) return true;
        this.discardPrompt.set(this.dirty());
        this.message.set(this.busy() ? 'Wait for the document request to finish.' : 'Save or discard the document before leaving.');
        return false;
    }

    private async run(operation: () => Promise<void>) {
        if (this.busy()) return;
        this.busy.set(true);
        this.error.set('');
        this.message.set('');
        const generation = this.editor.workspaceGeneration();
        try {
            await operation();
        } catch (error) {
            if (this.editor.workspaceGeneration() === generation) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (this.editor.workspaceGeneration() === generation) this.busy.set(false);
        }
    }

    private request<T>(data: unknown) {
        return this.editor.gameBuilder<T>('design', data);
    }

    protected worldLinks(id?: string) {
        return this.run(async () => {
            this.selected.set('');
            if (!id) this.worlds.set(await this.editor.worldBuilder<Library>('library', {}));
            else this.world.set(await this.editor.worldBuilder<WorldFile>('read_world', {id}));
        });
    }

    protected refresh() {
        return this.run(async () => {
            this.library.set(await this.request<DesignLibrary>({action: 'list'}));
        });
    }

    private resetTools() {
        this.view.set('guided');
        this.sectionIndex.set(0);
        this.selected.set('');
        this.requirements.set('');
        this.acceptance.set('');
        this.after.set('');
        this.priority.set('normal');
        this.validation.set(null);
        this.discardPrompt.set(false);
    }

    private open(document: DesignDocument | null) {
        this.resetTools();
        this.saved.set(document);
        this.draft.set(document);
        this.proposalBase.set(null);
    }

    private remember(document: DesignDocument) {
        this.saved.set(document);
        this.draft.set(document);
        this.library.update(value => ({
            ...value, documents: [...value.documents.filter(item => item.id !== document.id), document],
        }));
        this.discardPrompt.set(false);
    }

    protected create(importFile = false) {
        const template = this.template();
        if (!template || this.dirty()) return;
        return this.run(async () => {
            const draft = scaffold(template, this.library().documents);
            const markdown = importFile ? await this.editor.gameBuilder<string | null>('import_markdown', {}) : draft.markdown;
            if (markdown === null) return;
            this.open(null);
            this.draft.set({...draft, markdown});
            if (importFile) this.view.set('markdown');
        });
    }

    protected load(id: string) {
        if (this.dirty() || !id) return;
        return this.run(async () => this.open(await this.request<DesignDocument>({action: 'read', id})));
    }

    protected edit(changes: Partial<DesignDocument>) {
        this.draft.update(draft => draft ? {...draft, ...changes} : null);
        this.message.set('');
    }

    protected chooseKind(value: string) {
        const template = this.library().templates.find(option => option.kind === value);
        if (template) this.kind.set(template.kind);
    }

    protected rename(title: string) {
        const markdown = this.draft()?.markdown ?? '';
        this.edit({markdown: /^# /m.test(markdown)
            ? markdown.replace(/^# .*$/m, () => '# ' + title)
            : '# ' + title + '\n\n' + markdown});
    }

    protected changeSection(text: string) {
        const section = this.section();
        if (section) this.edit({markdown: replaceSection(this.draft()!.markdown, section, text)});
    }

    protected addSection(name: string) {
        const markdown = (this.draft()?.markdown.trimEnd() ?? '') + '\n\n## ' + name + '\n\n';
        this.edit({markdown});
        this.sectionIndex.set(this.sections().length - 1);
    }

    protected append(task: boolean) {
        let value = this.selected() ? '[[' + this.selected() + ']]' : '';
        if (task) {
            if (!this.requirements().trim()) return;
            const criterion = this.acceptance().trim();
            value = ['- [ ]', this.requirements().trim(), value, this.priority() === 'normal' ? '' : '[[priority:' + this.priority() + ']]',
                this.after() ? '[[after:' + this.after() + ']]' : '', criterion ? '| ' + criterion : ''].filter(Boolean).join(' ');
            this.requirements.set('');
            this.acceptance.set('');
            this.after.set('');
        }
        if (value && this.section()) this.changeSection([this.section()!.text.trimEnd(), value].filter(Boolean).join('\n'));
        this.selected.set('');
    }

    protected save(proposal = false) {
        if (this.conflict()) return;
        const draft = this.draft();
        const change = this.proposal();
        const base = this.proposalBase();
        if (proposal && (!base || !change || this.dirty() || base.hash !== change.expected_hash)) return;
        const source = proposal && base && change ? {...base, markdown: change.markdown} : draft;
        if (!source) return;
        return this.run(async () => {
            const updated = await this.request<DesignDocument>({
                action: 'save', id: source.id, kind: source.kind, markdown: source.markdown,
                expected_hash: source.hash || null, proposal,
            });
            this.remember(updated);
            this.message.set(source.shared ? 'Saved privately. Share this revision to enable AI access again.' : 'Document saved.');
            if (proposal) {
                this.proposalBase.set(null);
                this.proposalReviewed.emit();
            }
        });
    }

    protected discard() {
        this.open(this.saved());
        this.message.set('Draft discarded.');
    }

    protected exportMarkdown() {
        const draft = this.draft();
        if (!draft) return;
        return this.run(async () => {
            const saved = await this.editor.gameBuilder<boolean>('export_markdown', {name: draft.id, text: draft.markdown});
            if (saved) this.message.set('Markdown exported.');
        });
    }

    protected share() {
        const saved = this.saved();
        if (!saved || (!saved.shared && this.dirty())) return;
        return this.run(async () => {
            const {shared} = await this.request<{shared: boolean}>({
                action: 'share', id: saved.id, shared: !saved.shared, expected_hash: saved.hash,
            });
            const draft = this.draft();
            this.remember({...saved, shared});
            if (draft && draft.markdown !== saved.markdown) this.draft.set({...draft, shared});
            this.message.set(shared ? 'This revision is available to AI for this project session.' : 'Access revoked.');
        });
    }

    protected validate() {
        const draft = this.draft();
        if (!draft) return;
        return this.run(async () => {
            const result = await this.request<DesignReport>({
                action: 'validate', id: draft.id, markdown: draft.markdown, kind: draft.kind,
            });
            this.validation.set({source: draft, result, scene: this.editor.snapshot()?.active_scene_id, assets: this.editor.assetCatalogVersion()});
            this.view.set('tasks');
        });
    }

    protected async changeTask(task: DesignTask) {
        if (!this.report() || this.busy()) return;
        this.edit({markdown: updateTask(this.draft()!.markdown, task)});
        await this.validate();
    }

    protected async copyTask(task: DesignTask) {
        const source = this.draft();
        if (!source || !this.report()) return;
        try {
            await navigator.clipboard.writeText(taskBrief(source, task, this.dirty()));
            this.message.set('Task and source references copied to the clipboard.');
        } catch {
            this.error.set('Could not copy the task. Check clipboard access.');
        }
    }

    protected compare() {
        const proposal = this.proposal();
        if (!proposal || this.dirty()) return;
        return this.run(async () => {
            const base = await this.request<DesignDocument>({action: 'read', id: proposal.id});
            if (base.hash !== proposal.expected_hash || !base.shared) throw new Error('Revision changed or sharing was revoked.');
            if (proposal === this.proposal()) this.proposalBase.set(base);
        });
    }
}
