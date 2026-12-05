import {Component, computed, input, output, signal} from '@angular/core';
import type {ViewportAction, ViewportOrientation} from '../../../../core/editor/viewport-editor.models';
import {angles, cubeFaces, direction, directions, turn, type Turn, type Vector} from './view-cube';

interface Drag {
    id: number;
    x: number;
    y: number;
    start: Turn;
    hit?: string;
    moved: boolean;
}

@Component({
    selector: 'editor-view-axes',
    templateUrl: './view-axes.html',
    styleUrl: './view-axes.scss',
})
export class ViewAxes {
    readonly position = input.required<Vector>();
    readonly target = input.required<Vector>();
    readonly disabled = input(false);
    readonly floating = input(false);
    readonly orient = output<ViewportOrientation>();
    readonly move = output<ViewportAction>();
    protected readonly eye = computed(() => direction(this.position(), this.target()));
    protected readonly faces = computed(() => cubeFaces(this.eye()));
    protected readonly hover = signal<string | undefined>(undefined);
    protected readonly axes = computed(() => [
        {label: 'X', view: this.eye()[0] > .999 ? 'left' : 'right'},
        {label: 'Y', view: this.eye()[1] > .999 ? 'bottom' : 'top'},
        {label: 'Z', view: this.eye()[2] > .999 ? 'back' : 'front'},
    ] as const);
    private drag?: Drag;

    protected begin(event: PointerEvent): void {
        if (this.disabled() || this.drag || event.button !== 0) return;
        const button = event.currentTarget as HTMLButtonElement;
        button.focus({preventScroll: true});
        button.setPointerCapture(event.pointerId);
        this.drag = {id: event.pointerId, x: event.clientX, y: event.clientY,
            start: angles(this.eye()), hit: this.hit(event), moved: false};
    }

    protected track(event: PointerEvent): void {
        const drag = this.drag;
        if (!drag) {
            this.hover.set(this.hit(event));
            return;
        }
        if (drag.id !== event.pointerId || this.disabled()) return;
        const dx = event.clientX - drag.x;
        const dy = event.clientY - drag.y;
        if (!drag.moved && Math.hypot(dx, dy) < 3) return;
        drag.moved = true;
        this.hover.set(undefined);
        this.move.emit(turn(drag.start, dx * .012, dy * .012));
    }

    protected finish(event: PointerEvent): void {
        const drag = this.drag;
        if (!drag || drag.id !== event.pointerId) return;
        this.track(event);
        this.drag = undefined;
        this.hover.set(undefined);
        if (this.disabled() || drag.moved) return;
        const hit = directions.find(item => item.key === drag.hit);
        if (hit) this.move.emit(hit.action);
    }

    protected cancel(): void {
        if (this.drag?.moved && !this.disabled()) this.move.emit(this.drag.start);
        this.drag = undefined;
        this.hover.set(undefined);
    }

    protected key(event: KeyboardEvent): void {
        if (event.key === 'Escape' && this.drag) this.cancel();
        else if (event.key.startsWith('Arrow')) {
            const step = Math.PI / (event.shiftKey ? 36 : 12);
            const dx = event.key === 'ArrowLeft' ? -step : event.key === 'ArrowRight' ? step : 0;
            const dy = event.key === 'ArrowUp' ? -step : event.key === 'ArrowDown' ? step : 0;
            this.move.emit(turn(angles(this.eye()), dx, dy));
        } else return;
        event.preventDefault();
        event.stopPropagation();
    }

    private hit(event: PointerEvent): string | undefined {
        return event.target instanceof Element ? event.target.getAttribute('data-direction') ?? undefined : undefined;
    }
}
