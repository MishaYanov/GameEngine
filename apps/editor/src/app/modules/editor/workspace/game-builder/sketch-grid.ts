import {Component, computed, input, output, signal} from '@angular/core';

export const brushes = {
    f: 'Floor', w: 'Wall', e: 'Entrance', o: 'Obstacle', s: 'Spawn', n: 'NPC', g: 'Goal', '.': 'Erase',
};
export type Brush = keyof typeof brushes;
type Cell = {x: number; z: number};

export function resizeGrid(rows: string[], width: number, depth: number): string[] {
    const bound = (n: number) => Math.max(1, Math.min(64, Math.floor(n) || 1));
    return Array.from({length: bound(depth)}, (_, z) => (rows[z] ?? '').slice(0, bound(width)).padEnd(bound(width), '.'));
}

/** Stamp one contiguous rectangle. The player has a single spawn point. */
export function stamp(rows: string[], start: Cell, end: Cell, brush: Brush): string[] {
    if (brush === 's') {
        rows = rows.map(row => row.replaceAll('s', 'f'));
        start = end;
    }
    const left = Math.min(start.x, end.x);
    const right = Math.max(start.x, end.x);
    return rows.map((row, z) => z < Math.min(start.z, end.z) || z > Math.max(start.z, end.z)
        ? row : row.slice(0, left) + brush.repeat(right - left + 1) + row.slice(right + 1));
}

@Component({
    selector: 'editor-sketch-grid',
    templateUrl: './sketch-grid.html',
    styleUrl: './sketch-grid.scss',
})
export class SketchGrid {
    readonly grid = input.required<string[]>();
    readonly gridChange = output<string[]>();
    protected readonly tools = Object.entries(brushes);
    protected readonly names: Record<string, string> = {...brushes, '.': 'Empty'};
    protected readonly brush = signal<Brush>('f');
    protected readonly rectangle = signal(false);
    protected readonly undoStack = signal<string[][]>([]);
    protected readonly redoStack = signal<string[][]>([]);
    protected readonly cursor = signal({x: 0, z: 0});
    protected readonly preview = signal<string[] | null>(null);
    protected readonly rows = computed(() => this.preview() ?? this.grid());
    protected readonly width = computed(() => this.rows()[0]?.length ?? 0);
    private stroke: {pointer: number; start: Cell; last: Cell; brush: Brush} | null = null;

    protected choose(key: string): void { this.brush.set(key as Brush); }

    protected resize(width: number, depth: number): void {
        this.cursor.set({x: 0, z: 0});
        this.commit(resizeGrid(this.grid(), width, depth));
    }

    protected clear(): void { this.commit(resizeGrid([], this.width(), this.rows().length)); }

    protected history(undo: boolean): void {
        const from = undo ? this.undoStack : this.redoStack;
        const to = undo ? this.redoStack : this.undoStack;
        const grid = from().at(-1);
        if (!grid) return;
        from.update(items => items.slice(0, -1));
        to.update(items => [...items, this.grid()]);
        this.cursor.set({x: 0, z: 0});
        this.gridChange.emit(grid);
    }

    protected begin(event: PointerEvent, surface: HTMLElement): void {
        if (event.button || this.stroke || !event.isPrimary) return;
        event.preventDefault();
        surface.setPointerCapture(event.pointerId);
        const start = this.hit(event, surface);
        this.stroke = {pointer: event.pointerId, start, last: start, brush: this.brush()};
        this.cursor.set(start);
        this.preview.set(stamp(this.grid(), start, start, this.brush()));
    }

    protected move(event: PointerEvent, surface: HTMLElement): void {
        const stroke = this.stroke;
        if (!stroke || event.pointerId !== stroke.pointer) return;
        const end = this.hit(event, surface);
        if (end.x === stroke.last.x && end.z === stroke.last.z) return;
        this.cursor.set(end);
        if (this.rectangle()) this.preview.set(stamp(this.grid(), stroke.start, end, stroke.brush));
        else {
            const dx = end.x - stroke.last.x;
            const dz = end.z - stroke.last.z;
            const count = Math.max(Math.abs(dx), Math.abs(dz));
            let next = this.rows();
            for (let i = 1; i <= count; i++) {
                const cell = {x: stroke.last.x + Math.round(dx * i / count), z: stroke.last.z + Math.round(dz * i / count)};
                next = stamp(next, cell, cell, stroke.brush);
            }
            this.preview.set(next);
        }
        stroke.last = end;
    }

    protected finish(event: PointerEvent, accept: boolean): void {
        if (!this.stroke || this.stroke.pointer !== event.pointerId) return;
        if (accept) this.commit(this.rows());
        this.stroke = null;
        this.preview.set(null);
    }

    protected key(event: KeyboardEvent, x: number, z: number, surface: HTMLElement): void {
        switch (event.key) {
            case 'ArrowLeft': x--; break;
            case 'ArrowRight': x++; break;
            case 'ArrowUp': z--; break;
            case 'ArrowDown': z++; break;
            case ' ': case 'Enter': case 'Delete':
                this.commit(stamp(this.grid(), {x, z}, {x, z}, event.key === 'Delete' ? '.' : this.brush()));
                break;
            default: return;
        }
        event.preventDefault();
        event.stopPropagation();
        if (x < 0 || z < 0 || x >= this.width() || z >= this.rows().length) return;
        this.cursor.set({x, z});
        surface.querySelectorAll<HTMLButtonElement>('button')[z * this.width() + x]?.focus();
    }

    private commit(rows: string[]): void {
        if (rows.join('\n') === this.grid().join('\n')) return;
        this.undoStack.update(items => [...items.slice(-63), this.grid()]);
        this.redoStack.set([]);
        this.gridChange.emit(rows);
    }

    private hit(event: PointerEvent, surface: HTMLElement): Cell {
        const bounds = surface.getBoundingClientRect();
        const index = (span: number, position: number, size: number) =>
            Math.max(0, Math.min(span - 1, Math.floor(position * span / size)));
        return {x: index(this.width(), event.clientX - bounds.left, bounds.width),
            z: index(this.rows().length, event.clientY - bounds.top, bounds.height)};
    }
}
