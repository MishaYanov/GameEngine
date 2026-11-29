import {computed, DestroyRef, effect, inject, Injectable, signal, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {EMPTY_UI_DOCUMENT, type UiDocument, type UiDocumentAsset, type UiDocumentRecord, type UiWidget,
    type UiSlot, type UiWidgetKind} from '../../../../core/editor/ui-document.models';

type ReviewChoice = 'save' | 'discard' | 'cancel';

export interface HierarchyWidget {
    readonly widget: UiWidget;
    readonly depth: number;
}

function makeWidget(id: string, kind: UiWidgetKind): UiWidget {
    const widget: UiWidget = {
        id, kind, label: {
            panel: 'Panel', label: 'Label', image: 'Image', progress_bar: 'Progress Bar',
            button: 'Button', crosshair: 'Crosshair',
        }[kind],
        anchor: [0.5, 0.5], pivot: [0.5, 0.5], offset: [0, 0],
        size: kind === 'crosshair' ? [20, 20] : [240, kind === 'progress_bar' ? 24 : 56],
        color: kind === 'crosshair' ? [1, 1, 1, 1] : [0.36, 0.80, 0.72, 1],
    };
    switch (kind) {
        case 'panel': return {...widget, color: [0.09, 0.15, 0.20, 0.92]};
        case 'label': return {...widget, color: [0.93, 0.96, 1, 1], text: 'Text'};
        case 'button': return {...widget, text: 'Retry', action: 'restart'};
        case 'progress_bar': return {...widget, value: 0.75};
        default: return widget;
    }
}

@Injectable()
export class UiEditorService {
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    readonly available = computed(() => !!this.editor.snapshot() && !this.editor.playing() && this.editor.nativeAvailable);
    private readonly source = signal<UiDocumentRecord | null>(null);
    readonly asset = this.source.asReadonly();
    private readonly baseline = signal<UiDocument | null>(null);
    private readonly draft = signal<UiDocument | null>(null);
    readonly document = this.draft.asReadonly();
    readonly path = signal('game-hud.ui.json');
    private readonly initialPath = signal('game-hud.ui.json');
    readonly catalog = signal<readonly UiDocumentAsset[]>([]);
    readonly selection = signal<string | null>(null);
    readonly selected = computed(() => this.document()?.widgets.find(widget => widget.id === this.selection()) ?? null);
    readonly dirty = computed(() => this.draft() !== this.baseline() ||
        (!!this.draft() && !this.source() && this.path() !== this.initialPath()));
    readonly pending = signal(false);
    readonly refreshing = signal(false);
    readonly status = signal<string | null>(null);
    readonly error = signal<string | null>(null);
    readonly confirming = signal(false);
    readonly slot = signal<UiSlot>('hud');
    readonly assignedId = computed(() => {
        const project = this.editor.snapshot()?.project;
        return (this.slot() === 'hud' ? project?.game_hud : project?.game_pause_ui) ?? null;
    });
    readonly assetFiles = this.editor.catalogueFiles;
    private readonly history = signal<{past: readonly UiDocument[]; future: readonly UiDocument[]}>({past: [], future: []});
    private review: ((continued: boolean) => void) | null = null;
    private knownGeneration = -1;
    private catalogEpoch = 0;
    readonly canSave = computed(() => this.available() && !this.pending() && !!this.draft() &&
        (this.dirty() || !this.source()) && (this.source() !== null || this.path().endsWith('.ui.json')));
    readonly canSaveProject = computed(() => this.available() && !this.pending() && this.editor.snapshot()?.project_dirty === true);
    readonly canAdd = computed(() => (this.draft()?.widgets.length ?? 0) < 256 && !this.pending());
    readonly canUndo = computed(() => this.available() && !this.pending() && !!this.history().past.length);
    readonly canRedo = computed(() => this.available() && !this.pending() && !!this.history().future.length);
    readonly hierarchy = computed<readonly HierarchyWidget[]>(() => {
        const children = new Map<string | undefined, UiWidget[]>();
        for (const widget of this.draft()?.widgets ?? []) {
            const siblings = children.get(widget.parent) ?? [];
            siblings.push(widget);
            children.set(widget.parent, siblings);
        }
        const rows: HierarchyWidget[] = [];
        const visit = (parent: string | undefined, depth: number) => {
            for (const widget of children.get(parent) ?? []) {
                rows.push({widget, depth});
                visit(widget.id, depth + 1);
            }
        };
        visit(undefined, 0);
        return rows;
    });
    readonly validParents = computed(() => {
        const current = this.selected();
        const widgets = this.draft()?.widgets ?? [];
        if (!current) return [];
        const descendants = this.subtree(current.id, widgets);
        return widgets.filter(widget => widget.kind === 'panel' && !descendants.has(widget.id));
    });

    constructor() {
        effect(() => {
            const generation = this.editor.workspaceGeneration();
            untracked(() => {
                if (generation === this.knownGeneration) return;
                this.knownGeneration = generation;
                this.clear();
                this.catalog.set([]);
                this.slot.set('hud');
                this.pending.set(false);
                this.refreshing.set(false);
                this.error.set(null);
                this.status.set(null);
                this.finishReview(false);
            });
        });
        this.destroy.onDestroy(() => this.finishReview(false));
    }

    async refresh(): Promise<void> {
        if (!this.available() || this.refreshing()) return;
        const generation = this.editor.workspaceGeneration();
        const epoch = this.catalogEpoch;
        this.refreshing.set(true);
        void this.editor.assets().catch(() => undefined);
        try {
            const scope = await this.editor.authoringScope(generation);
            const catalog = await this.editor.listUiDocuments(scope);
            if (this.isCurrent(generation) && epoch === this.catalogEpoch) this.catalog.set(catalog);
        } catch (cause) {
            if (this.isCurrent(generation)) this.reportError(cause);
        } finally {
            if (this.isCurrent(generation)) this.refreshing.set(false);
        }
    }

    async open(id: string): Promise<boolean> {
        if (!this.available() || this.pending()) return false;
        if (this.source()?.id === id) return true;
        const generation = this.editor.workspaceGeneration();
        if (!await this.reviewNavigation() || !this.isCurrent(generation) || !this.available()) return false;
        return this.perform(async generation => {
            const scope = await this.editor.authoringScope(generation);
            const record = await this.editor.openUiDocument(id, scope);
            if (this.isCurrent(generation)) this.load(record);
        });
    }

    async startNew(folder = ''): Promise<void> {
        const generation = this.editor.workspaceGeneration();
        if (!this.available() || this.pending() || !await this.reviewNavigation() ||
            !this.isCurrent(generation) || !this.available()) return;
        this.load(null);
        const existing = new Set(this.catalog().map(entry => entry.path.toLowerCase()));
        const base = folder ? folder + '/game-hud' : 'game-hud';
        let destination = base + '.ui.json';
        for (let suffix = 2; existing.has(destination.toLowerCase()); suffix++) destination = base + '-' + suffix + '.ui.json';
        this.path.set(destination);
        this.initialPath.set(destination);
    }

    async save(): Promise<boolean> {
        const document = this.draft();
        if (!document || !this.canSave()) return false;
        return this.perform(async generation => {
            const scope = await this.editor.authoringScope(generation);
            const current = this.source();
            const record = await this.editor.saveUiDocument(current ? null : this.path().trim(), document, current, scope);
            if (!this.isCurrent(generation)) return;
            this.catalogEpoch++;
            this.source.set(record);
            this.baseline.set(document);
            this.catalog.update(assets => [...assets.filter(asset => asset.id !== record.id), record]
                .sort((a, b) => a.path.localeCompare(b.path)));
        });
    }

    chooseSlot(slot: string): void {
        if (slot === 'hud' || slot === 'pause') this.slot.set(slot);
    }

    async assign(id: string | null): Promise<void> {
        if (!this.available() || this.pending() || this.dirty()) return;
        const slot = this.slot();
        await this.perform(async generation => {
            const scope = await this.editor.authoringScope(generation);
            await this.editor.assignGameHud(id, slot, scope);
            if (this.isCurrent(generation)) this.status.set('Screen assignment changed. Save Project to keep it.');
        });
    }

    async saveProject(): Promise<void> {
        if (!this.canSaveProject()) return;
        await this.perform(async generation => {
            await this.editor.saveProject();
            if (this.isCurrent(generation)) this.status.set('Project settings saved.');
        });
    }

    reviewNavigation(): boolean | Promise<boolean> {
        if (this.pending()) return false;
        if (!this.dirty()) return true;
        if (this.review) return false;
        this.confirming.set(true);
        return new Promise(resolve => { this.review = resolve; });
    }

    async settleNavigation(choice: ReviewChoice): Promise<void> {
        if (!this.review || this.pending()) return;
        if (choice === 'save' && !await this.save()) return;
        if (choice === 'discard') {
            const baseline = this.baseline();
            this.draft.set(baseline);
            this.path.set(this.initialPath());
            this.ensureSelection();
            this.history.set({past: [], future: []});
        }
        this.finishReview(choice !== 'cancel');
    }

    arrangeStack(panel: UiWidget, axis: 0 | 1): void {
        const document = this.draft();
        if (!document || panel.kind !== 'panel') return;
        let start = 8;
        const widgets = document.widgets.map(widget => {
            if (widget.parent !== panel.id) return widget;
            const offset: UiWidget['offset'] = axis === 0 ? [start, 8] : [8, start];
            start += widget.size[axis] + 8;
            return {...widget, anchor: [0, 0] as const, anchor_max: undefined, pivot: [0, 0] as const, offset};
        });
        if (start > 16_384) {
            this.error.set('The arranged widgets exceed the canvas coordinate limit.');
            return;
        }
        this.commit({...document, widgets});
    }

    updateWidget(id: string, patch: Partial<Omit<UiWidget, 'id'>>): void {
        const doc = this.draft();
        if (!doc) return;
        this.commit({...doc, widgets: doc.widgets.map(widget => widget.id === id ? {...widget, ...patch} : widget)});
    }

    add(kind: UiWidgetKind): void {
        const doc = this.draft();
        if (!doc || !this.canAdd()) return;
        const id = this.freeId(kind.replace('_', '-'), new Set(doc.widgets.map(widget => widget.id)));
        const widget = makeWidget(id, kind);
        const parent = this.selected()?.kind === 'panel' && kind !== 'crosshair' ? this.selected()?.id : undefined;
        this.commit({...doc, widgets: [...doc.widgets, {...widget, parent}]});
        this.selection.set(id);
    }

    duplicate(widget: UiWidget): void {
        const doc = this.draft();
        if (!doc) return;
        const ids = new Set(doc.widgets.map(item => item.id));
        const selectedTree = this.subtree(widget.id, doc.widgets);
        if (doc.widgets.length + selectedTree.size > 256) {
            this.error.set('The UI Document can contain up to 256 widgets.');
            return;
        }
        const replacements = new Map<string, string>();
        for (const item of selectedTree) replacements.set(item, this.freeId(item, ids));
        const copies = doc.widgets.filter(item => selectedTree.has(item.id)).map(item => ({
            ...item,
            id: replacements.get(item.id) ?? item.id,
            parent: item.parent ? replacements.get(item.parent) ?? item.parent : undefined,
            label: item.id === widget.id ? (item.label + ' Copy').slice(0, 80) : item.label,
        }));
        this.commit({...doc, widgets: [...doc.widgets, ...copies]});
        this.selection.set(replacements.get(widget.id) ?? widget.id);
    }

    delete(widget: UiWidget): void {
        const doc = this.draft();
        if (!doc) return;
        const removed = this.subtree(widget.id, doc.widgets);
        this.commit({...doc, widgets: doc.widgets.filter(item => !removed.has(item.id))});
        this.ensureSelection();
    }

    canMove(widget: UiWidget, direction: -1 | 1): boolean {
        return this.available() && !this.pending() && this.adjacentSibling(widget, direction) !== undefined;
    }

    move(widget: UiWidget, direction: -1 | 1): void {
        const doc = this.draft();
        const adjacent = this.adjacentSibling(widget, direction);
        if (!doc || !adjacent) return;
        this.commit({...doc, widgets: doc.widgets.map(item => item === widget ? adjacent
            : item === adjacent ? widget : item)});
    }

    private adjacentSibling(widget: UiWidget, direction: -1 | 1): UiWidget | undefined {
        const siblings = this.draft()?.widgets.filter(item => item.parent === widget.parent) ?? [];
        const index = siblings.indexOf(widget);
        return index < 0 ? undefined : siblings[index + direction];
    }

    undo(): void {
        const current = this.draft();
        const {past, future} = this.history();
        const previous = past.at(-1);
        if (!current || !previous || !this.canUndo()) return;
        this.history.set({past: past.slice(0, -1), future: [current, ...future]});
        this.draft.set(previous);
        this.ensureSelection();
    }

    redo(): void {
        const current = this.draft();
        const {past, future} = this.history();
        const next = future[0];
        if (!current || !next || !this.canRedo()) return;
        this.history.set({past: [...past, current], future: future.slice(1)});
        this.draft.set(next);
        this.ensureSelection();
    }

    preview(doc: UiDocument, width: number, height: number) {
        return this.editor.previewUiDocument(doc, width, height);
    }

    snapshot() { return this.editor.snapshot(); }

    readTexture(id: string): Promise<Blob> {
        const snapshot = this.editor.snapshot();
        if (!snapshot) return Promise.reject(new Error('Open a project before previewing a texture.'));
        return this.editor.particleSprite(id, this.editor.workspaceGeneration(), snapshot.revision);
    }

    private async perform(work: (generation: number) => Promise<void>): Promise<boolean> {
        if (this.pending()) return false;
        const generation = this.editor.workspaceGeneration();
        this.pending.set(true);
        this.error.set(null);
        this.status.set(null);
        try {
            await work(generation);
            return this.isCurrent(generation);
        } catch (cause) {
            if (this.isCurrent(generation)) this.reportError(cause);
            return false;
        } finally {
            if (this.isCurrent(generation)) this.pending.set(false);
        }
    }

    private reportError(cause: unknown): void {
        this.error.set(cause instanceof Error ? cause.message : String(cause));
    }

    private isCurrent(generation: number): boolean {
        return !this.destroy.destroyed && generation === this.editor.workspaceGeneration();
    }

    private finishReview(continued: boolean): void {
        const review = this.review;
        this.review = null;
        this.confirming.set(false);
        review?.(continued);
    }

    private load(record: UiDocumentRecord | null): void {
        const document = record?.document ?? EMPTY_UI_DOCUMENT;
        this.source.set(record);
        this.baseline.set(document);
        this.draft.set(document);
        this.path.set(record?.path ?? 'game-hud.ui.json');
        this.initialPath.set(this.path());
        this.selection.set(document.widgets[0]?.id ?? null);
        this.history.set({past: [], future: []});
    }

    private clear(): void {
        this.source.set(null);
        this.baseline.set(null);
        this.draft.set(null);
        this.selection.set(null);
        this.history.set({past: [], future: []});
    }

    private freeId(stem: string, used: Set<string>): string {
        const base = stem.slice(0, 24);
        let candidate = base;
        for (let suffix = 2; used.has(candidate); suffix++) candidate = base + '-' + suffix;
        used.add(candidate);
        return candidate;
    }

    private subtree(id: string, widgets: readonly UiWidget[]): Set<string> {
        const result = new Set([id]);
        for (let i = 0; i < widgets.length; i++) {
            let added = false;
            for (const widget of widgets) {
                if (!result.has(widget.id) && widget.parent && result.has(widget.parent)) {
                    added = true;
                    result.add(widget.id);
                }
            }
            if (!added) break;
        }
        return result;
    }

    private commit(document: UiDocument): void {
        const current = this.draft();
        if (!current || !this.available() || this.pending() || JSON.stringify(current) === JSON.stringify(document)) return;
        this.history.update(history => ({past: [...history.past.slice(-63), current], future: []}));
        this.draft.set(document);
    }

    private ensureSelection(): void {
        if (!this.selected()) this.selection.set(this.draft()?.widgets[0]?.id ?? null);
    }
}
