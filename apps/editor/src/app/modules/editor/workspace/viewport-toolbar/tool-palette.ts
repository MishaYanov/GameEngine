import {afterNextRender, Component, computed, DestroyRef, ElementRef, inject, input} from '@angular/core';
import {type Group, groups, type Point} from './palette-layout';
import {ViewportPalettes} from './viewport-palettes';

@Component({
    selector: 'editor-tool-palette',
    template: `
        @if (offset()) {
            <button type="button" class="grip" [attr.aria-label]="'Move ' + label() + ' tools or press Enter to dock'"
                    title="Drag or use arrows to move · Enter to dock"
                    (pointerdown)="begin($event)" (pointermove)="move($event)" (pointerup)="end(true)"
                    (lostpointercapture)="end(false)" (keydown)="key($event)"
                    (click)="$event.detail === 0 && palettes.setMode(group(), 'dock')">
                <svg viewBox="0 0 8 14" aria-hidden="true">
                    <path d="M2 2h.1M6 2h.1M2 7h.1M6 7h.1M2 12h.1M6 12h.1"
                          fill="none" stroke="currentColor" stroke-linecap="round" stroke-width="2"/>
                </svg>
            </button>
        }
        <ng-content/>
    `,
    host: {
        role: 'group',
        '[attr.aria-label]': 'label() + " palette"',
        '[hidden]': 'palettes.mode(group()) === "hide"',
        '[attr.data-viewport-tool]': 'clip()',
        '[style.left.px]': 'offset()?.x',
        '[style.top.px]': 'offset()?.y',
    },
    styles: [`
        :host { display: inline-flex; align-items: center; gap: var(--space-1); flex-wrap: wrap; }
        :host([hidden]) { display: none; }
        :host([data-viewport-tool]) {
            position: absolute; z-index: 3; width: max-content; max-width: calc(100% - 20px);
            border: 1px solid var(--color-border-strong); border-radius: var(--radius-sm);
            background: var(--color-pane); padding: 3px 5px 3px 1px;
        }
        .grip {
            align-self: stretch; min-height: 24px; width: 20px; padding: 0;
            color: var(--color-text-secondary); background: transparent; border: 0;
            cursor: grab; touch-action: none; user-select: none;
        }
        .grip:hover { color: var(--color-text); background: var(--color-control-hover); }
        .grip:active { cursor: grabbing; }
        svg { width: 8px; height: 14px; }
    `],
})
export class ToolPalette {
    readonly group = input.required<Group>();
    protected readonly palettes = inject(ViewportPalettes);
    protected readonly label = computed(() => groups.find(item => item.id === this.group())!.label);
    protected readonly offset = computed(() => this.palettes.offset(this.group()));
    protected readonly clip = computed(() => {
        const p = this.offset();
        return p ? this.group() + ':' + p.x + ',' + p.y : null;
    });
    private drag?: {pointer: number; origin: Point};

    constructor() {
        const host = inject(ElementRef<HTMLElement>).nativeElement;
        const destroy = inject(DestroyRef);
        afterNextRender(() => {
            if (typeof ResizeObserver === 'undefined') return;
            const observer = new ResizeObserver(() => {
                const {width, height} = host.getBoundingClientRect();
                if (!width || !height) return;
                // Reserve grip and cube space before floating, so docking at narrow sizes is stable.
                const floating = host.hasAttribute('data-viewport-tool');
                this.palettes.measure(this.group(), floating ? {width, height} :
                    this.group() === 'cube' ? {width: 126, height: 122} : {width: width + 36, height: height + 8});
            });
            observer.observe(host);
            destroy.onDestroy(() => observer.disconnect());
        });
    }

    protected begin(event: PointerEvent): void {
        const p = this.palettes.position(this.group());
        if (event.button !== 0 || !p || this.drag) return;
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        this.drag = {pointer: event.pointerId, origin: {x: p.x - event.clientX, y: p.y - event.clientY}};
    }

    protected move(event: PointerEvent): void {
        if (this.drag?.pointer !== event.pointerId) return;
        this.palettes.preview(this.group(), {
            x: this.drag.origin.x + event.clientX, y: this.drag.origin.y + event.clientY,
        });
    }

    protected end(commit: boolean): void {
        if (!this.drag) return;
        this.drag = undefined;
        this.palettes.finish(this.group(), commit);
    }

    protected key(event: KeyboardEvent): void {
        const p = this.palettes.position(this.group());
        if (!p) return;
        if (event.key === 'Escape' && this.drag) this.end(false);
        else if (event.key.startsWith('Arrow')) {
            const step = event.shiftKey ? 40 : 8;
            this.palettes.preview(this.group(), {
                x: p.x + (event.key === 'ArrowLeft' ? -step : event.key === 'ArrowRight' ? step : 0),
                y: p.y + (event.key === 'ArrowUp' ? -step : event.key === 'ArrowDown' ? step : 0),
            });
            this.palettes.finish(this.group(), true);
        } else return;
        event.stopPropagation();
        event.preventDefault();
    }
}
