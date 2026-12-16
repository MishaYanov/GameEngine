import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, inject, input, linkedSignal, output, signal} from '@angular/core';
import type {SceneId, Vec2} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {WorldGridDraft, WorldGridReview} from '../../../../core/editor/world-authoring.models';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

type GridNumberField = Exclude<keyof WorldGridDraft, 'world' | 'origin_xz'>;
type DraftNumber = GridNumberField | 'originX' | 'originZ';

const DEFAULT_CELL_SIZE = 500;

@Component({
    selector: 'editor-world-grid',
    imports: [DecimalInput, EditorIcon],
    templateUrl: './world-grid.html',
    styleUrl: './world-grid.scss',
})
export class WorldGrid {
    readonly worldId = input.required<SceneId>();
    readonly cancelled = output<void>();
    readonly created = output<void>();
    protected readonly draft = linkedSignal({
        source: this.worldId,
        computation: (world): WorldGridDraft => ({
            world, origin_xz: [-1500, -1500], cell_size_metres: DEFAULT_CELL_SIZE,
            columns: 6, rows: 6, min_y: -10, max_y: 100, preload_distance: 110, release_distance: 185,
        }),
    });
    protected readonly fields = [
        {id: 'originX', label: 'Origin X (m)', step: 'any'},
        {id: 'originZ', label: 'Origin Z (m)', step: 'any'},
        {id: 'cell_size_metres', label: 'Cell size (m)', step: 'any'},
        {id: 'columns', label: 'Columns', step: '1'},
        {id: 'rows', label: 'Rows', step: '1'},
        {id: 'min_y', label: 'Minimum Y (m)', step: 'any'},
        {id: 'max_y', label: 'Maximum Y (m)', step: 'any'},
        {id: 'preload_distance', label: 'Preload distance (m)', step: 'any'},
        {id: 'release_distance', label: 'Release distance (m)', step: 'any'},
    ] as const;
    protected readonly pending = signal<'preview' | 'create' | null>(null);
    protected readonly error = signal<string | null>(null);
    protected readonly valid = computed(() => {
        const draft = this.draft();
        return !!draft.world && [...draft.origin_xz, ...this.fields.map(field => this.number(field.id))].every(Number.isFinite) &&
            draft.cell_size_metres > 0 && Number.isSafeInteger(draft.columns) && Number.isSafeInteger(draft.rows) &&
            draft.columns > 0 && draft.rows > 0 && draft.columns <= 64 && draft.rows <= 64 &&
            draft.min_y < draft.max_y && draft.preload_distance > 0 && draft.release_distance > draft.preload_distance;
    });
    private readonly editor = inject(EditorService);
    private readonly reviewed = signal<{
        readonly draft: WorldGridDraft;
        readonly review: WorldGridReview
    } | null>(null);
    protected readonly preview = computed(() => {
        const reviewed = this.reviewed();
        return reviewed && reviewed.draft === this.draft() && reviewed.review.workspaceGeneration === this.editor.workspaceGeneration()
        && reviewed.review.request.expected_revision === this.editor.snapshot()?.revision
            ? reviewed.review.preview : null;
    });
    private readonly drag = signal<{
        readonly pointer: number;
        readonly start: Vec2;
        readonly end: Vec2;
        readonly radius: number
    } | null>(null);
    protected readonly radius = computed(() => {
        const dragging = this.drag();
        if (dragging) return dragging.radius;
        const draft = this.draft();
        const x = draft.origin_xz[0];
        const z = draft.origin_xz[1];
        const reach = Math.max(Math.abs(x), Math.abs(z), Math.abs(x + draft.columns * draft.cell_size_metres),
            Math.abs(z + draft.rows * draft.cell_size_metres), 1500);
        return Number.isFinite(reach) ? reach : 1500;
    });
    protected readonly diagram = computed(() => {
        const draft = this.draft();
        const drag = this.drag();
        const shape = drag && this.shapeFromDrag(drag.start, drag.end);
        const count = shape ?? draft;
        if ((!this.valid() && !drag) || !count.columns || !count.rows) return null;
        const half = this.radius();
        const step = draft.cell_size_metres / (2 * half) * 100;
        return {
            left: (count.origin_xz[0] + half) * 100 / (2 * half),
            top: (count.origin_xz[1] + half) * 100 / (2 * half),
            width: step * count.columns,
            height: step * count.rows,
            columns: count.columns, rows: count.rows,
        };
    });

    protected number(id: DraftNumber): number {
        return id === 'originX' ? this.draft().origin_xz[0] : id === 'originZ' ? this.draft().origin_xz[1] : this.draft()[id];
    }

    protected change(id: DraftNumber, value: number): void {
        this.error.set(null);
        this.draft.update(draft => id === 'originX'
            ? {...draft, origin_xz: [value, draft.origin_xz[1]]}
            : id === 'originZ' ? {...draft, origin_xz: [draft.origin_xz[0], value]}
                : {...draft, [id]: value});
    }

    protected beginDrag(event: PointerEvent): void {
        if (event.button !== 0 || this.pending() || !Number.isFinite(this.draft().cell_size_metres) ||
            this.draft().cell_size_metres <= 0) return;
        const radius = this.radius();
        const point = this.worldPoint(event, radius);
        if (!point) return;
        (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
        this.drag.set({pointer: event.pointerId, start: point, end: point, radius});
    }

    protected moveDrag(event: PointerEvent): void {
        const drag = this.drag();
        if (!drag || event.pointerId !== drag.pointer) return;
        const point = this.worldPoint(event, drag.radius);
        if (point) this.drag.set({...drag, end: point});
    }

    protected endDrag(event: PointerEvent): void {
        const drag = this.drag();
        if (!drag || event.pointerId !== drag.pointer) return;
        if (event.type === 'pointerup') {
            this.error.set(null);
            this.draft.update(draft => ({...draft, ...this.shapeFromDrag(drag.start, drag.end)}));
        }
        this.drag.set(null);
    }

    protected async review(): Promise<void> {
        if (this.pending() || !this.valid()) return;
        const draft = this.draft();
        const generation = this.editor.workspaceGeneration();
        this.error.set(null);
        this.pending.set('preview');
        this.reviewed.set(null);
        try {
            const review = await this.editor.previewWorldGrid(draft);
            if (this.draft() === draft && this.editor.workspaceGeneration() === generation) this.reviewed.set({
                draft,
                review
            });
        } catch (error) {
            if (this.draft() === draft && this.editor.workspaceGeneration() === generation) {
                this.error.set(error instanceof Error ? error.message : String(error));
            }
        } finally {
            this.pending.set(null);
        }
    }

    protected async create(): Promise<void> {
        const reviewed = this.reviewed();
        if (!reviewed || !this.preview() || this.pending()) return;
        this.error.set(null);
        this.pending.set('create');
        try {
            await this.editor.createWorldGrid(reviewed.review);
            if (this.editor.workspaceGeneration() === reviewed.review.workspaceGeneration) this.created.emit();
        } catch (error) {
            if (this.editor.workspaceGeneration() === reviewed.review.workspaceGeneration) {
                this.error.set(error instanceof Error ? error.message : String(error));
            }
        } finally {
            this.pending.set(null);
        }
    }

    private worldPoint(event: PointerEvent, radius: number): Vec2 | null {
        const {left, top, width, height} = (event.currentTarget as HTMLElement).getBoundingClientRect();
        if (width <= 0 || height <= 0) return null;
        const coordinate = (value: number, start: number, span: number) =>
            (Math.max(0, Math.min(1, (value - start) / span)) * 2 - 1) * radius;
        return [coordinate(event.clientX, left, width), coordinate(event.clientY, top, height)];
    }

    private shapeFromDrag(first: Vec2, last: Vec2): Pick<WorldGridDraft, 'origin_xz' | 'rows' | 'columns'> {
        const size = this.draft().cell_size_metres;
        const snap = (a: number, b: number) => Math.floor(Math.min(a, b) / size) * size;
        const x = snap(first[0], last[0]);
        const z = snap(first[1], last[1]);
        return {
            origin_xz: [x, z],
            columns: Math.max(1, Math.ceil((Math.max(first[0], last[0]) - x) / size)),
            rows: Math.max(1, Math.ceil((Math.max(first[1], last[1]) - z) / size)),
        };
    }
}
