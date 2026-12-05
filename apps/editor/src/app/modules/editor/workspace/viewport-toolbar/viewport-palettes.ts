import {computed, effect, ElementRef, inject, Injectable, signal} from '@angular/core';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {arrange, type Frame, type Group, type Layout, type Point, readLayout, type Size} from './palette-layout';

@Injectable()
export class ViewportPalettes {
    private readonly toolbar = inject(ElementRef<HTMLElement>).nativeElement;
    private readonly viewport = inject(ViewportEditorService);
    private readonly layout = signal<Layout>({});
    private readonly frame = signal<Frame | null>(null);
    private readonly sizes = signal<Partial<Record<Group, Size>>>({});
    private readonly dragging = signal<{id: Group; position: Point} | null>(null);
    private readonly positions = computed(() => {
        const frame = this.frame();
        if (!frame) return {};
        const drag = this.dragging();
        const layout = drag ? {...this.layout(), [drag.id]: {mode: 'float', position: drag.position}} : this.layout();
        return arrange(frame, this.sizes(), layout, drag?.id);
    });

    constructor() {
        inject(EditorComponentService).connectConfig<Layout>(() => 'editor.viewport-tools', this.layout, {}, readLayout);
        effect(onCleanup => {
            const surface = this.viewport.surface?.();
            if (!surface || typeof ResizeObserver === 'undefined') {
                this.frame.set(null);
                return;
            }
            const observer = new ResizeObserver(() => {
                const rect = surface.getBoundingClientRect();
                const origin = this.toolbar.getBoundingClientRect();
                this.frame.set(rect.width >= 560 && rect.height + origin.height >= 270 && rect.height > 0
                    ? {x: rect.left - origin.left, y: rect.top - origin.top, width: rect.width, height: rect.height}
                    : null);
            });
            observer.observe(surface);
            observer.observe(this.toolbar);
            onCleanup(() => observer.disconnect());
        });
    }

    measure(id: Group, size: Size): void {
        this.sizes.update(sizes => ({...sizes, [id]: size}));
    }

    mode(id: Group) {
        return this.layout()[id]?.mode ?? 'float';
    }

    setMode(id: Group, mode: string): void {
        if (mode !== 'float' && mode !== 'dock' && (mode !== 'hide' || id === 'view')) return;
        this.layout.update(layout => ({...layout, [id]: {...layout[id], mode}}));
    }

    position(id: Group): Point | undefined {
        return this.positions()[id];
    }

    offset(id: Group): Point | undefined {
        const p = this.position(id);
        const frame = this.frame();
        return p && frame ? {x: p.x + frame.x, y: p.y + frame.y} : undefined;
    }

    preview(id: Group, position: Point): void {
        this.dragging.set({id, position});
    }

    finish(id: Group, commit: boolean): void {
        if (this.dragging()?.id !== id) return;
        const position = this.position(id);
        if (commit && position) this.layout.update(layout => ({...layout, [id]: {mode: 'float', position}}));
        this.dragging.set(null);
    }

    reset(): void {
        this.dragging.set(null);
        this.layout.set({});
    }
}
