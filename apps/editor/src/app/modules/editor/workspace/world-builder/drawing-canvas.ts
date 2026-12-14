import {Component, computed, ElementRef, inject, input, linkedSignal, signal, viewChild} from '@angular/core';
import {projectWorldMap} from '../world-map/world-map-projection';
import {type ControlPoint, type Pair, type WorldReview, assignedBucket, isBuilding, palette, point} from './world-builder.models';
import {WorldSession} from './world-session';

interface Gesture {
    id: number;
    start: Pair;
    offset: Pair;
    mode: 'pan' | 'trace' | 'point' | 'item';
    target?: string;
}

type XZ = Pick<ControlPoint, 'x' | 'z'>;
const offset = (a: XZ, b: XZ) => Math.hypot(a.x - b.x, a.z - b.z);
function ringPath(points: XZ[], close: boolean): string {
    return points.length ? 'M' + points.map(p => p.x + ' ' + p.z).join('L') + (close ? 'Z' : '') : '';
}

/** Match the generator's Hermite samples so width, corners and handles agree. */
export function curvePath(points: ControlPoint[], bounds: [number, number, number, number]): string {
    if (points.length < 3 || points.length > 64 || points.some(p => p.asset || p.bucket || p.reroll)) {
        return ringPath(points, false);
    }
    const [x, z, x1, z1] = bounds;
    const samples: XZ[] = [];
    const steps = Math.min(6, Math.floor(127 / (points.length - 1)));
    const tangent = (a: XZ, b: XZ, length: number): XZ => {
        const scale = length / (offset(a,b) || 1);
        return {x: (b.x - a.x) * scale, z: (b.z - a.z) * scale};
    };
    for (let i = 0; i + 1 < points.length; i++) {
        const p = points[i], q = points[i + 1];
        const length = offset(p,q);
        const n = Math.min(steps, Math.max(1, Math.floor(length / 1.25)));
        const u = tangent(points[i-1] ?? p, q, length);
        const v = tangent(p, points[i+2] ?? q, length);
        samples.push(p);
        for (let j = 1; j < n; j++) {
            const t = j / n;
            const axis = (k: keyof XZ) => p[k] + (q[k]-p[k])*t*t*(3-2*t) + (u[k]*(1-t)-v[k]*t)*t*(1-t);
            const pt = {x: axis('x'), z: axis('z')};
            if (pt.x >= x && pt.x <= x1 && pt.z >= z && pt.z <= z1 &&
                offset(samples.at(-1)!,pt) >= .5 && offset(pt,q) >= .5) samples.push(pt);
        }
    }
    samples.push(points.at(-1)!);
    return ringPath(samples,false);
}

@Component({
    selector: 'editor-world-drawing',
    templateUrl: './drawing-canvas.html',
    styleUrls: ['./world-controls.scss', './drawing-canvas.scss'],
})
export class DrawingCanvas {
    protected readonly state = inject(WorldSession);
    readonly review = input<WorldReview | null>(null);
    readonly disabled = input(false);
    protected readonly world = this.state.recipe;
    protected readonly box = computed(() => {
        const [x, z, endX, endZ] = this.world().bounds;
        return {x, z, width: Math.max(.1, endX - x), depth: Math.max(.1, endZ - z)};
    });
    protected readonly cells = computed(() => {
        const snap = this.state.editor.snapshot();
        const cells = snap?.project.world_regions?.filter(region => region.world === snap.active_scene_id) ?? [];
        return projectWorldMap(cells, ({bounds: {min, max}}) => ({minX: min[0], minZ: min[2], maxX: max[0], maxZ: max[2]}))?.cells ?? [];
    });
    private readonly worldId = computed(() => this.world().id);
    protected readonly zoom = linkedSignal({source: this.worldId, computation: () => 1});
    protected readonly pan = linkedSignal({source: this.worldId, computation: (): Pair => [0, 0]});
    protected readonly unit = computed(() => Math.max(this.box().width, this.box().depth) / (100 * this.zoom()));
    protected readonly pending = linkedSignal<ControlPoint[]>(() => {
        this.state.discardStroke();
        this.state.layer()?.id;
        return [];
    });
    protected readonly cursor = linkedSignal(() => {
        const box = this.world().bounds;
        return {x: (box[0] + box[2]) / 2, z: (box[1] + box[3]) / 2};
    });
    protected readonly hover = signal<XZ | null>(null);
    protected readonly gesture = signal<Gesture | null>(null);
    protected readonly mode = computed(() => this.state.tool());
    protected readonly tracing = computed(() => this.mode() === 'brush' || this.mode() === 'erase');
    protected readonly canFinish = computed(() => this.pending().length >= (this.mode() === 'area' ? 3 : this.mode() === 'line' ? 2 : 1));
    protected readonly draft = computed(() => ringPath([...this.pending(), ...(this.hover() ? [this.hover()!] : [])], this.mode() === 'area'));
    protected readonly shapes = computed(() => {
        const world = this.world();
        const visible = new Set(world.layers.filter(layer => layer.enabled).map(layer => layer.id));
        return world.drawings.filter(drawing => visible.has(drawing.layer)).map(drawing => {
            const closed = drawing.kind === 'area';
            const bucket = assignedBucket(world, drawing);
            const path = bucket?.kind === 'paths' && drawing.kind === 'line' ? curvePath(drawing.points, world.bounds) :
                ringPath(drawing.points, closed) + drawing.holes.map(hole => ringPath(hole, true)).join('');
            const color = drawing.kind === 'erase' ? '#fc9888' : drawing.road === 'river' ? '#57d5ff' : palette[bucket?.kind ?? 'custom'];
            const border = this.state.byId(drawing.border);
            return {drawing, path, closed, color, border: border ? palette[border.kind] : color,
                thick: ['brush', 'erase'].includes(drawing.kind) || (!closed && ['mountains', 'paths'].includes(bucket?.kind ?? ''))};
        });
    });
    protected readonly segments = computed(() => {
        const selected = this.state.drawing();
        if (!selected || !this.state.layer().enabled) return [];
        return selected.points.map((p, i, all) => {
            const to = all[i + 1] ?? (selected.kind === 'area' ? all[0] : null);
            return {p, to, color: p.bucket ? palette[this.state.byId(p.bucket)?.kind ?? 'custom'] : ''};
        });
    });
    protected readonly items = computed(() => {
        const pins = new Map(this.world().pins.map(pin => [pin.id, pin]));
        const buckets = new Map(this.world().buckets.map(b => [b.id, b]));
        const layers = new Set(this.world().layers.filter(l => l.enabled).map(l => l.id));
        const active = new Set(this.world().drawings.filter(d => layers.has(d.layer)).map(d => d.id));
        return this.review()?.placements.filter(item => active.has(item.drawing)).map(item => {
            const pin = pins.get(item.id);
            const bucket = buckets.get(item.bucket);
            const source = bucket?.entries.find(entry => entry.id === item.entry);
            const [x, , z] = pin?.position ?? item.position;
            const lot = source && isBuilding(source.asset) ? {
                transform: 'translate(' + x + ' ' + z + ') rotate(' + (-item.yaw) + ') scale(' + item.scale + ')',
                w: source.length, d: source.depth ?? 4, tint: source.floors === 2 ? '#e8b960' : source.asset === 'starter:workshop' ? '#92aaca' : '#ce916f',
            } : undefined;
            return {item, x, z, color: palette[bucket?.kind ?? 'custom'], pinned: pin?.fixed,
                lot, radius: Math.max((source?.radius ?? .35) * item.scale, .32 * this.unit())};
        }) ?? [];
    });
    private readonly plane = viewChild.required<ElementRef<SVGSVGElement>>('plane');

    protected fit(): void { this.pan.set([0, 0]); this.zoom.set(1); }
    protected wheel(event: WheelEvent): void {
        if (event.ctrlKey || event.metaKey) return;
        event.preventDefault();
        const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
        this.zoomAt(event.deltaY < 0 ? 1.2 : 1 / 1.2, [event.clientX - bounds.left - bounds.width / 2,
            event.clientY - bounds.top - bounds.height / 2]);
    }
    protected zoomAt(factor: number, anchor: Pair = [0, 0]): void {
        const current = this.zoom();
        const target = Math.min(16, Math.max(1, current * factor));
        if (target === 1) return this.fit();
        const ratio = target / current;
        const [x, z] = this.pan();
        this.pan.set([anchor[0] + (x - anchor[0]) * ratio, anchor[1] + (z - anchor[1]) * ratio]);
        this.zoom.set(target);
    }

    protected start(event: PointerEvent): void {
        if (this.gesture() || this.disabled() || ![0, 1].includes(event.button)) return;
        const holder = event.currentTarget as HTMLElement;
        const capture = (mode: Gesture['mode'], target?: string) => {
            this.gesture.set({id: event.pointerId, start: [event.clientX, event.clientY], offset: this.pan(), mode, target});
            holder.setPointerCapture?.(event.pointerId);
        };
        holder.focus({preventScroll: true});
        if (event.button === 1) {
            event.preventDefault();
            return capture('pan');
        }
        const target = (event.target as Element).closest<SVGElement>('[data-target]');
        const at = this.worldPoint(event);
        if (!at) return;
        this.cursor.set(at);
        if (this.mode() === 'select') {
            const id = target?.getAttribute('data-target') ?? '';
            const marker = target?.getAttribute('data-kind');
            if (marker === 'control' || marker === 'segment') {
                this.state.segmentId.set(id);
                this.state.selected.set(null);
                this.state.page.set('Inspector');
                if (marker === 'control') capture('point', id);
                return;
            }
            if (marker === 'item') {
                const item = this.items().find(p => p.item.id === id)?.item;
                if (item) {
                    this.state.selectPlacement(item);
                    capture('item', id);
                }
                return;
            }
            this.state.selectDrawing(this.world().drawings.find(item => item.id === id));
            if (!id) capture('pan');
            return;
        }
        if (this.tracing()) {
            this.pending.set([point(at.x, at.z)]);
            capture('trace');
        } else this.append(at);
    }

    protected move(event: PointerEvent): void {
        const drag = this.gesture();
        if (this.disabled() || drag && event.pointerId !== drag.id) return;
        if (drag?.mode === 'pan') {
            this.pan.set([drag.offset[0] + event.clientX - drag.start[0], drag.offset[1] + event.clientY - drag.start[1]]);
            return;
        }
        const at = this.worldPoint(event);
        this.hover.set(at);
        if (!at) return;
        this.cursor.set(at);
        if (drag?.mode === 'trace') this.append(at);
    }

    protected end(event: PointerEvent): void {
        const drag = this.gesture();
        if (drag?.id !== event.pointerId) return;
        this.gesture.set(null);
        if (this.disabled()) return this.cancel();
        if (drag.mode === 'trace') return this.finish();
        const at = this.worldPoint(event);
        if (!at || Math.hypot(event.clientX - drag.start[0], event.clientY - drag.start[1]) < 3) return;
        if (drag.mode === 'point' && drag.target) this.state.patchPoint(drag.target, {x: at.x, z: at.z});
        const selected = this.state.selected();
        if (drag.mode === 'item' && selected && selected.id === drag.target) {
            this.state.pinPlacement(selected, {entry: this.state.pin()?.entry || selected.entry, position: [at.x, selected.position[1], at.z]});
        }
    }

    protected cancelPointer(event: PointerEvent): void {
        if (event.pointerId === this.gesture()?.id) this.cancel();
    }
    protected cancel(): void {
        this.gesture.set(null);
        this.pending.set([]);
        this.hover.set(null);
        if (this.state.hole()) this.state.useTool('select');
    }
    protected finish(): void {
        if (!this.canFinish()) return;
        this.state.finish(this.pending());
        this.pending.set([]);
        this.hover.set(null);
    }

    protected key(event: KeyboardEvent): void {
        if (this.disabled() || event.altKey || event.metaKey || event.ctrlKey) return;
        const step = this.state.snap() || .1;
        const delta: Record<string, Pair> = {ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step]};
        if (event.key in delta) {
            const [dx, dz] = delta[event.key];
            const {x, z} = this.cursor();
            const [minX, minZ, maxX, maxZ] = this.world().bounds;
            this.cursor.set({x: Math.min(maxX, Math.max(minX, x + dx)), z: Math.min(maxZ, Math.max(minZ, z + dz))});
            this.hover.set(this.cursor());
        } else if (event.key === 'Escape') this.cancel();
        else if (event.key === 'Backspace') this.pending.update(points => points.slice(0, -1));
        else if (event.key === 'Enter') this.finish();
        else if (event.key === ' ' && this.mode() !== 'select') this.append(this.cursor());
        else return;
        event.preventDefault();
        event.stopPropagation();
    }

    private append(at: XZ): void {
        if (this.mode() === 'point') return this.state.finish([point(at.x, at.z)]);
        const last = this.pending().at(-1);
        if (last && offset(last, at) < (this.tracing() ? Math.max(.15, this.unit()) : .001)) return;
        if (this.pending().length >= (this.tracing() ? 512 : 128)) {
            this.state.error.set('Point limit reached. Finish this shape and start another.');
            return;
        }
        this.pending.update(points => [...points, point(at.x, at.z)]);
    }

    private worldPoint(event: PointerEvent): XZ | null {
        const bounds = this.plane().nativeElement.getBoundingClientRect();
        if (!bounds.width || !bounds.height) return null;
        const box = this.box();
        const snap = this.state.snap();
        const coordinate = (relative: number, min: number, length: number) => {
            const value = min + relative * length;
            return Math.max(min, Math.min(min + length, snap ? Math.round(value / snap) * snap : +value.toFixed(3)));
        };
        return {x: coordinate((event.clientX - bounds.left) / bounds.width, box.x, box.width),
            z: coordinate((event.clientY - bounds.top) / bounds.height, box.z, box.depth)};
    }
}
