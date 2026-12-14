import {computed, inject, Injectable, linkedSignal, Service, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {
    type AssetBucket, type ControlPoint, type Drawing, type Kind, type Layer, type Pin, type Placement, type Tool,
    type WorldFile, type WorldRecipe, type WorldStatus, blank, entry, assignedBucket, remapMembership, shape, title, uid,
} from './world-builder.models';

export type Page = 'World' | 'Buckets' | 'Inspector' | 'Library' | 'Review';

interface Draft {
    recipe: WorldRecipe;
    source?: WorldFile;
    proposal?: string;
    tags: string;
    description: string;
}

class Changes {
    // Track the grouped scene edit independently of saved, portable library copies.
    applied: string | null | undefined;
    readonly draft = signal<Draft | null>(null);
    readonly past = signal<Draft[]>([]);
    readonly future = signal<Draft[]>([]);
    readonly clean = signal<Draft | null>(null);
    readonly dirty = computed(() => this.draft() !== this.clean());
    // Geometry and buckets are immutable. History shares untouched arrays between changes.
    replace(next: Draft, clean = false): void {
        const value = this.draft();
        if (value) this.past.update(list => [...list.slice(-63), value]);
        this.future.set([]);
        this.draft.set(next);
        if (clean) this.clean.set(next);
    }
    history(redo: boolean): void {
        const [from, to] = redo ? [this.future, this.past] : [this.past, this.future];
        const previous = from().at(-1);
        const value = this.draft();
        if (!previous || !value) return;
        to.update(list => [...list, value]);
        from.update(list => list.slice(0, -1));
        this.draft.set(previous);
    }
}

/** Switching tools or starting Play removes the World tab. Keep each scene's draft for this project only. */
@Service()
export class WorldDrafts {
    private readonly editor = inject(EditorService);
    private readonly drafts = linkedSignal({source: this.editor.workspaceGeneration, computation: () => new Map<string, Changes>()});
    readonly active = computed(() => {
        const scene = this.editor.snapshot()?.active_scene_id ?? '';
        const drafts = this.drafts();
        const history = drafts.get(scene) ?? new Changes();
        drafts.set(scene, history);
        return history;
    });
    canLeaveProject(): boolean {
        return ![...this.drafts().values()].some(history => history.dirty())
            || window.confirm('Leave the project and discard unsaved World Builder drafts? Save a blueprint first to keep editable drawings.');
    }
}

@Injectable()
export class WorldSession {
    readonly editor = inject(EditorService);
    readonly history = inject(WorldDrafts).active;
    readonly draft = computed(() => this.history().draft());
    readonly recipe = computed(() => this.draft()!.recipe);
    readonly status = signal<WorldStatus | null>(null);
    readonly page = signal<Page>('World');
    readonly tool = signal<Tool>('select');
    readonly snap = signal(1);
    readonly notice = signal('');
    readonly error = signal('');
    readonly layerId = signal('');
    readonly drawingId = signal('');
    readonly segmentId = signal('');
    readonly bucketId = signal('');
    readonly paint = signal('');
    readonly selected = signal<Placement | null>(null);
    readonly hole = signal(false);
    readonly discardStroke = signal(0);
    readonly layer = computed(() => this.recipe().layers.find(item => item.id === this.layerId()) ?? this.recipe().layers[0]);
    readonly drawing = computed(() => this.recipe().drawings.find(item => item.id === this.drawingId()));
    readonly segment = computed(() => this.drawing()?.points.find(p => p.id === this.segmentId()));
    readonly bucket = computed(() => this.recipe().buckets.find(item => item.id === this.bucketId()) ?? this.recipe().buckets[0]);
    readonly pin = computed(() => this.recipe().pins.find(item => item.id === this.selected()?.id));
    readonly fill = computed(() => {
        const drawing = this.drawing();
        return drawing && assignedBucket(this.recipe(), drawing);
    });
    readonly activePaint = computed(() => this.byId(this.paint() || this.layer()?.bucket));
    readonly scope = computed(() => [this.editor.workspaceGeneration(), this.editor.snapshot()?.active_scene_id,
        this.editor.snapshot()?.revision, this.editor.assetCatalogVersion()].join(':'));
    readonly revision = computed(() => this.editor.snapshot()?.document?.organization?.world_revision ?? null);
    readonly canExport = computed(() => {
        const draft = this.draft();
        return !!draft?.source?.hash && !this.history().dirty() && draft.source.recipe === draft.recipe;
    });
    readonly scene = computed(() => this.editor.workspaceGeneration() + ':' + this.editor.snapshot()?.active_scene_id);
    readonly isProposal = computed(() => !!this.draft()?.proposal);

    byId(id: string): AssetBucket | undefined {
        return this.recipe().buckets.find(item => item.id === id);
    }

    change(change: Partial<WorldRecipe>): void {
        const draft = this.draft();
        if (!draft || draft.proposal) return;
        this.history().replace({...draft, recipe: {...draft.recipe, ...change}});
        this.error.set('');
        this.notice.set('');
    }

    load(recipe: WorldRecipe, source?: WorldFile, proposal?: string, clean = false): void {
        this.history().replace({recipe, source, proposal, tags: source?.tags.join(', ') ?? '',
            description: source?.description ?? ''}, clean);
        this.resetSelection();
        this.page.set('World');
    }

    preset(starter: 'empty' | 'forest' | 'village' | 'crossroads'): void {
        const status = this.status();
        if (!status) return;
        const template = starter === 'empty' ? status.forest : status[starter];
        if (!template) return;
        this.load(starter === 'empty' ? blank(status.forest) : {...template, id: uid()});
        this.notice.set('Draft loaded. Preview to see how it changes the active scene.');
    }

    resetSelection(): void {
        this.layerId.set('');
        this.selectDrawing();
        this.bucketId.set('');
        this.paint.set('');
        this.useTool('select');
        this.error.set('');
        this.notice.set('');
    }

    historyStep(redo: boolean): void {
        this.history().history(redo);
        this.resetSelection();
    }

    useTool(tool: Tool): void {
        this.tool.set(tool);
        this.discardStroke.update(n => n + 1);
        this.hole.set(false);
    }

    selectLayer(layer: Layer): void {
        this.layerId.set(layer.id);
        this.paint.set('');
        this.selectDrawing();
        this.page.set('Inspector');
    }

    selectDrawing(drawing?: Drawing, segment = ''): void {
        this.selected.set(null);
        this.drawingId.set(drawing?.id ?? '');
        this.segmentId.set(segment);
        if (drawing) {
            this.layerId.set(drawing.layer);
            this.page.set('Inspector');
        }
    }

    selectPlacement(item: Placement): void {
        const drawing = this.recipe().drawings.find(d => d.id === item.drawing);
        if (!drawing || !this.byId(item.bucket)) return;
        this.selectDrawing(drawing);
        this.selected.set(item);
        this.page.set('Inspector');
    }

    addLayer(): void {
        const layers = this.recipe().layers;
        const layer = {id: uid(), name: 'Layer ' + (layers.length + 1), bucket: this.activePaint()?.id ?? '', enabled: true};
        this.change({layers: [...layers, layer]});
        this.selectLayer(layer);
    }

    patchLayer(patch: Partial<Layer>): void {
        this.change({layers: remapMembership(this.recipe().layers, this.layer().id, patch)});
    }

    rerollLayer(): void {
        const layer = this.layer();
        if (!layer?.enabled) return;
        this.change({drawings: this.recipe().drawings.map(d => d.layer === layer.id && d.kind !== 'erase'
            ? {...d, reroll: (d.reroll + 1) >>> 0} : d)});
    }

    moveLayer(layer: Layer, offset: number): void {
        const layers = [...this.recipe().layers];
        const index = layers.indexOf(layer);
        if (index < 0 || !layers[index + offset]) return;
        layers.splice(index, 1);
        layers.splice(index + offset, 0, layer);
        this.change({layers});
    }

    newBucket(kind: Kind, asset: string): void {
        const bucket = {id: uid(), kind, name: title(kind) + ' ' + (this.recipe().buckets.length + 1),
            entries: [entry(asset, kind)]};
        this.putBucket(bucket);
    }

    putBucket(bucket: AssetBucket): void {
        const buckets = this.recipe().buckets.filter(item => item.id !== bucket.id);
        this.change({buckets: [...buckets, bucket]});
        this.bucketId.set(bucket.id);
        this.paint.set(bucket.id);
        this.page.set('Buckets');
    }

    patchBucket(patch: Partial<AssetBucket>): void {
        this.change({buckets: remapMembership(this.recipe().buckets, this.bucket().id, patch)});
    }

    chooseBucket(bucket: AssetBucket): void {
        this.bucketId.set(bucket.id);
        this.paint.set(bucket.id);
        this.page.set('Buckets');
    }

    finish(points: ControlPoint[]): void {
        if (this.hole()) {
            const target = this.drawing();
            if (target?.kind === 'area') this.patchDrawing({holes: [...target.holes, points]});
            this.useTool('select');
            return;
        }
        const tool = this.tool();
        if (tool === 'select') return;
        const drawing = shape(tool, this.layer(), points, this.activePaint());
        drawing.bucket = this.paint();
        this.change({drawings: [...this.recipe().drawings, drawing]});
        this.selectDrawing(drawing);
    }

    patchDrawing(patch: Partial<Drawing>, drawing = this.drawing()): void {
        if (drawing) this.change({drawings: remapMembership(this.recipe().drawings, drawing.id, patch)});
    }

    patchPoint(id: string, patch: Partial<ControlPoint>, ring = -1): void {
        const drawing = this.drawing();
        if (!drawing) return;
        if (ring < 0) this.patchDrawing({points: remapMembership(drawing.points, id, patch)});
        else this.patchDrawing({holes: drawing.holes.map((loop, index) => index === ring ? remapMembership(loop, id, patch) : loop)});
    }

    removeDrawing(): void {
        const id = this.drawingId();
        const {drawings, pins} = this.recipe();
        this.change({drawings: drawings.filter(item => item.id !== id), pins: pins.filter(pin => pin.drawing !== id)});
        this.selectDrawing();
    }

    pinPlacement(item: Placement, patch: Partial<Pin> | null): void {
        const pins = this.recipe().pins.filter(pin => pin.id !== item.id);
        if (patch) pins.push({id: item.id, drawing: item.drawing, position: item.position, entry: item.entry,
            ...(patch.fixed !== false ? {scale: item.scale, yaw: item.yaw} : {}),
            fixed: true, detached: false, reroll: this.pin()?.reroll ?? 0, ...patch});
        this.change({pins});
    }

    reroll(): void {
        const item = this.selected();
        const segment = this.segment();
        const drawing = this.drawing();
        if (item && !this.pin()?.fixed) this.pinPlacement(item, {position: null, fixed: false, entry: '', reroll: (this.pin()?.reroll ?? 0) + 1});
        else if (!item && segment) this.patchPoint(segment.id, {reroll: segment.reroll + 1});
        else if (!item && drawing) this.patchDrawing({reroll: drawing.reroll + 1});
    }
}
