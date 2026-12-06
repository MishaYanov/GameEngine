import {
    afterNextRender,
    Component,
    computed,
    DestroyRef,
    effect,
    ElementRef,
    inject,
    Injectable,
    input,
    output,
    signal,
    viewChild,
} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';

type Axis = 'top' | 'front' | 'right';
type Point = readonly [number, number];
interface Frame {
    center: Point;
    span: number;
}
interface Projection {
    frame: Frame;
    image: string | null;
    selected: string | null;
    bounds_only: number;
    limited: boolean;
}
interface Size {
    width: number;
    height: number;
}

interface ViewScope {
    generation: number;
    revision: number;
    axis: Axis;
    size: Size;
    cutaway: boolean;
    context: string;
    restrictions: string;
    refresh: number;
}

@Injectable()
class PickOrder {
    latest = 0;
}

export function panFrame(frame: Frame, dx: number, dy: number, width: number): Frame {
    const scale = frame.span / Math.max(width, 1);
    return {center: [frame.center[0] - dx * scale, frame.center[1] - dy * scale], span: frame.span};
}

@Component({
    selector: 'editor-orthographic-tile',
    template: `
        <header>
            <strong>{{ axis() }}</strong>
            <button type="button" title="Frame all visible meshes" (click)="fit(false)">All</button>
            <button type="button" title="Frame selected meshes" (click)="fit(true)">Frame</button>
            <button
                type="button"
                title="Cut away geometry in front of the selection in this view"
                [attr.aria-label]="'Cutaway ' + axis()"
                [attr.aria-pressed]="cutaway()"
                (click)="cutaway.set(!cutaway())"
            >
                Cut
            </button>
            <button type="button" [attr.aria-label]="'Zoom out ' + axis()" (click)="zoom(1.5)">−</button>
            <button type="button" [attr.aria-label]="'Zoom in ' + axis()" (click)="zoom(1 / 1.5)">+</button>
            @if (axis() === 'top') {
                <button type="button" (click)="closeRequested.emit()" title="Return to one viewport">
                    Single
                </button>
            }
        </header>
        <div
            #surface
            tabindex="0"
            role="group"
            [attr.aria-label]="
                axis() +
                ' orthographic view. Drag or use arrows to pan. Scroll or use plus and minus to zoom. Click a mesh to select.'
            "
            (pointerdown)="begin($event)"
            (pointerup)="finish($event)"
            (lostpointercapture)="cancel($event)"
            (wheel)="wheel($event)"
            (keydown)="key($event)"
        >
            @if (result()?.image; as image) {
                <img [src]="image" alt="" draggable="false" />
            }
            @if (message()) {
                <span role="status">{{ message() }}</span>
            } @else if (result(); as view) {
                <small
                    >{{ view.frame.span.toPrecision(3) }} m wide
                    @if (view.bounds_only) {
                        · {{ view.bounds_only }} bounds only
                    }
                    @if (view.limited) {
                        · preview limit
                    }
                </small>
            }
        </div>
    `,
    styles: [
        `
            :host {
                min-width: 0;
                min-height: 0;
                display: flex;
                flex-direction: column;
                background: var(--color-pane);
            }
            header {
                display: flex;
                align-items: center;
                gap: 3px;
                padding: 3px;
                flex-wrap: wrap;
            }
            strong {
                margin-right: auto;
                text-transform: capitalize;
            }
            button {
                min-width: 24px;
                padding: 2px 5px;
            }
            button[aria-pressed='true'] {
                color: var(--color-action);
                border-color: currentColor;
            }
            div {
                flex: 1;
                min-height: 0;
                position: relative;
                overflow: hidden;
                touch-action: none;
                cursor: crosshair;
                background: #22272e;
            }
            img {
                width: 100%;
                height: 100%;
                pointer-events: none;
            }
            span,
            small {
                position: absolute;
                bottom: 4px;
                left: 5px;
                right: auto;
                padding: 2px 5px;
                background: #171b20e0;
                color: #e3eaef;
                pointer-events: none;
            }
        `,
    ],
})
export class OrthographicTile {
    readonly axis = input.required<Axis>();
    readonly selected = output<string>();
    readonly closeRequested = output<void>();
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly picks = inject(PickOrder);
    private readonly lifetime = inject(DestroyRef);
    private readonly surface = viewChild.required<ElementRef<HTMLElement>>('surface');
    private readonly size = signal<Size | null>(null);
    private readonly context = computed(
        () => this.editor.workspaceGeneration() + '/' + this.editor.snapshot()?.active_scene_id,
    );
    private readonly restrictions = computed(() => {
        const state = this.viewport.state();
        return JSON.stringify([state?.hidden_meshes, state?.isolated_roots, state?.pick_locked_meshes]);
    });
    private readonly generation = computed(() => this.viewport.state()?.workspace_generation);
    private readonly revision = computed(() => this.editor.snapshot()?.revision);
    private readonly refresh = signal(0);
    private readonly scope = computed<ViewScope | null>(() => {
        const size = this.size(), generation = this.generation(), revision = this.revision();
        return size && generation != null && revision != null ? {
            size, generation, revision, axis: this.axis(), cutaway: this.cutaway(),
            context: this.context(), restrictions: this.restrictions(), refresh: this.refresh(),
        } : null;
    });
    private frame: Frame | null = null;
    private fitSelection = true;
    protected readonly cutaway = signal(true);
    private previousContext = '';
    private visibleScope: ViewScope | null = null;
    private rendering = false;
    private timer?: ReturnType<typeof setTimeout>;
    protected readonly result = signal<Projection | null>(null);
    protected readonly message = signal('Preparing view…');
    private drag: {x: number; y: number; pointer: number; pick: number; scope: ViewScope} | null = null;

    constructor() {
        afterNextRender(() => {
            if (typeof ResizeObserver === 'undefined') return;
            const observer = new ResizeObserver(([entry]) => {
                const {width, height} = entry.contentRect;
                const scale = Math.min(devicePixelRatio, 900 / Math.max(width, height));
                this.size.set(
                    width && height
                        ? {
                              width: Math.max(32, Math.round(width * scale)),
                              height: Math.max(32, Math.round(height * scale)),
                          }
                        : null,
                );
            });
            observer.observe(this.surface().nativeElement);
            this.lifetime.onDestroy(() => observer.disconnect());
        });
        effect(() => {
            this.scope();
            if (this.previousContext !== this.context()) {
                this.previousContext = this.context();
                this.frame = null;
                this.drag = null;
                this.visibleScope = null;
                this.result.set(null);
            }
            this.schedule(120, 0);
        });
        this.lifetime.onDestroy(() => clearTimeout(this.timer));
    }

    private schedule(delay: number, retry: number): void {
        clearTimeout(this.timer);
        this.timer = setTimeout(() => void this.render(retry), delay);
    }

    private request(scope: ViewScope, pick: Point | null) {
        return invoke<Projection>('editor_orthographic_view', {
            request: {
                generation: scope.generation,
                revision: scope.revision,
                axis: scope.axis,
                ...scope.size,
                frame: this.frame,
                fit_selection: this.fitSelection,
                cutaway: scope.cutaway,
                pick,
            },
        });
    }

    private async render(retry: number): Promise<void> {
        const scope = this.scope();
        if (this.rendering || !scope) return;
        this.rendering = true;
        this.message.set('Updating…');
        try {
            const result = await this.request(scope, null);
            if (!this.isCurrent(scope)) return;
            this.frame = result.frame;
            this.visibleScope = scope;
            this.result.set(result);
            this.message.set('');
        } catch (error) {
            if (this.isCurrent(scope)) {
                this.message.set(String(error));
                if (retry < 5) this.schedule(400 * (retry + 1), retry + 1);
            }
        } finally {
            this.rendering = false;
            if (!this.lifetime.destroyed && !this.isCurrent(scope)) this.schedule(60, 0);
        }
    }

    private isCurrent(scope: ViewScope): boolean {
        return !this.lifetime.destroyed && this.scope() === scope;
    }

    protected fit(selection: boolean): void {
        this.frame = null;
        this.fitSelection = selection;
        this.cutaway.set(selection);
        this.refresh.update((n) => n + 1);
    }

    protected zoom(factor: number): void {
        if (!this.frame) return;
        this.frame = {...this.frame, span: Math.min(1e7, Math.max(0.01, this.frame.span * factor))};
        this.refresh.update((n) => n + 1);
    }

    protected wheel(event: WheelEvent): void {
        event.preventDefault();
        this.zoom(event.deltaY > 0 ? 1.18 : 1 / 1.18);
    }

    protected key(event: KeyboardEvent): void {
        if (!this.frame) return;
        const moves: Record<string, Point> = {
            ArrowUp: [0, 30],
            ArrowDown: [0, -30],
            ArrowLeft: [30, 0],
            ArrowRight: [-30, 0],
        };
        if (event.key === '+' || event.key === '=') this.zoom(1 / 1.5);
        else if (event.key === '-') this.zoom(1.5);
        else if (Object.hasOwn(moves, event.key)) this.pan(...moves[event.key]);
        else return;
        event.preventDefault();
        event.stopPropagation();
    }

    private pan(dx: number, dy: number): void {
        if (!this.frame) return;
        this.frame = panFrame(this.frame, dx, dy, this.surface().nativeElement.clientWidth);
        this.refresh.update((n) => n + 1);
    }

    protected begin(event: PointerEvent): void {
        const scope = this.scope();
        if (event.button !== 0 || this.drag || !scope || this.visibleScope !== scope) return;
        this.drag = {x: event.clientX, y: event.clientY, pointer: event.pointerId, pick: ++this.picks.latest, scope};
        this.surface().nativeElement.setPointerCapture(event.pointerId);
    }

    protected cancel(event: PointerEvent): void {
        if (this.drag?.pointer === event.pointerId) this.drag = null;
    }

    protected async finish(event: PointerEvent): Promise<void> {
        const drag = this.drag;
        if (drag?.pointer !== event.pointerId) return;
        this.drag = null;
        const {scope} = drag;
        if (!this.isCurrent(scope) || this.visibleScope !== scope) return;
        const dx = event.clientX - drag.x, dy = event.clientY - drag.y;
        if (Math.hypot(dx, dy) > 3) {
            this.pan(dx, dy);
            return;
        }
        if (this.rendering) return;
        const rect = this.surface().nativeElement.getBoundingClientRect();
        if (rect.width <= 0 || rect.height <= 0) return;
        const x = (event.clientX - rect.left) / rect.width, y = (event.clientY - rect.top) / rect.height;
        if (x < 0 || x > 1 || y < 0 || y > 1) return;
        const current = () => this.isCurrent(scope) && drag.pick === this.picks.latest;
        try {
            const hit = await this.request(scope, [x, y]);
            if (current() && hit.selected) this.selected.emit(hit.selected);
        } catch (error) {
            if (current()) this.message.set(String(error));
        }
    }
}

@Component({
    selector: 'editor-orthographic-views',
    imports: [OrthographicTile],
    providers: [PickOrder],
    template: `@for (axis of axes; track axis) {
        <editor-orthographic-tile
            [axis]="axis"
            (selected)="selected.emit($event)"
            (closeRequested)="closeRequested.emit()"
        />
    }`,
    styles: [':host {display:contents}'],
})
export class OrthographicViews {
    protected readonly axes = ['top', 'front', 'right'] as const;
    readonly selected = output<string>();
    readonly closeRequested = output<void>();
}
