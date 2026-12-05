import {afterNextRender, DestroyRef, Directive, DOCUMENT, effect, ElementRef, inject, input} from '@angular/core';

let nextTooltipId = 0;
const visibleTooltip = new WeakMap<Document, EditorTooltip>();
const SHOW_DELAY_MS = 350;
const LEAVE_DELAY_MS = 120;
const VIEWPORT_MARGIN = 4;
const ANCHOR_GAP = 6;

/** Displays an editor hint while its control is hovered or has keyboard focus. */
@Directive({
    selector: '[editorTooltip]',
    host: {
        class: 'editor-tooltip-trigger',
        '(pointerenter)': 'enter($event)',
        '(pointerleave)': 'leave()',
        '(pointerdown)': 'dismiss()',
        '(focusin)': 'focus($event)',
        '(focusout)': 'blur($event)',
    },
})
export class EditorTooltip {
    readonly editorTooltip = input.required<string>();
    private readonly document = inject(DOCUMENT);
    private readonly host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    private readonly view = this.document.defaultView;
    private readonly bubble = this.document.createElement('span');
    private trigger: HTMLElement | undefined;
    private hovered = false;
    private bubbleHovered = false;
    private focused = false;
    private timer: number | undefined;

    constructor() {
        this.bubble.id = `editor-tooltip-${nextTooltipId++}`;
        this.bubble.className = 'editor-tooltip-bubble';
        this.bubble.setAttribute('role', 'tooltip');
        this.bubble.hidden = true;
        this.bubble.addEventListener('pointerenter', () => {
            this.bubbleHovered = true;
            this.clearTimer();
        });
        this.bubble.addEventListener('pointerleave', () => {
            this.bubbleHovered = false;
            this.closeIfIdle();
        });
        afterNextRender(() => {
            // Keep the hint out of scrolling panes.
            this.document.body.append(this.bubble);
            this.trigger = this.host.querySelector<HTMLElement>('button, input, select') ?? this.host;
            const describedBy = [this.trigger.getAttribute('aria-describedby'), this.bubble.id].filter(Boolean);
            this.trigger.setAttribute('aria-describedby', describedBy.join(' '));
        });
        effect(() => {
            this.bubble.textContent = this.editorTooltip();
            if (!this.bubble.hidden) this.position();
        });
        inject(DestroyRef).onDestroy(() => {
            this.dismiss();
            const descriptions = this.trigger?.getAttribute('aria-describedby')?.split(/\s+/)
                .filter(id => id && id !== this.bubble.id) ?? [];
            if (descriptions.length) this.trigger?.setAttribute('aria-describedby', descriptions.join(' '));
            else this.trigger?.removeAttribute('aria-describedby');
            this.bubble.remove();
        });
    }

    protected enter(event: PointerEvent): void {
        if (event.pointerType === 'touch') return;
        this.hovered = true;
        this.clearTimer();
        if (this.bubble.hidden) this.timer = this.view?.setTimeout(() => this.show(), SHOW_DELAY_MS);
    }

    protected leave(): void {
        this.hovered = false;
        this.closeIfIdle();
    }

    protected focus(event: FocusEvent): void {
        if (event.target instanceof Element && event.target.matches(':focus-visible')) {
            this.focused = true;
            this.show();
        }
    }

    protected blur(event: FocusEvent): void {
        if (event.relatedTarget instanceof Node && this.host.contains(event.relatedTarget)) return;
        this.focused = false;
        this.closeIfIdle();
    }

    protected readonly dismiss = (): void => {
        this.clearTimer();
        if (this.bubble.hidden) return;
        this.bubble.hidden = true;
        this.bubble.removeAttribute('data-viewport-tool');
        this.bubbleHovered = false;
        if (visibleTooltip.get(this.document) === this) visibleTooltip.delete(this.document);
        this.document.removeEventListener('keydown', this.onKeyDown);
        this.document.removeEventListener('scroll', this.position, true);
        this.view?.removeEventListener('resize', this.position);
        this.view?.removeEventListener('blur', this.dismiss);
    };

    private show(): void {
        this.clearTimer();
        if (!this.bubble.isConnected || !this.bubble.textContent || !this.bubble.hidden) return;
        visibleTooltip.get(this.document)?.dismiss();
        visibleTooltip.set(this.document, this);
        this.bubble.hidden = false;
        this.position();
        if (this.bubble.hidden) return;
        this.document.addEventListener('keydown', this.onKeyDown);
        this.document.addEventListener('scroll', this.position, {capture: true, passive: true});
        this.view?.addEventListener('resize', this.position);
        this.view?.addEventListener('blur', this.dismiss);
    }

    private closeIfIdle(): void {
        this.clearTimer();
        if (!this.hovered && !this.bubbleHovered && !this.focused && !this.bubble.hidden) {
            this.timer = this.view?.setTimeout(this.dismiss, LEAVE_DELAY_MS);
        }
    }

    private clearTimer(): void {
        if (this.timer === undefined) return;
        this.view?.clearTimeout(this.timer);
        this.timer = undefined;
    }

    private readonly onKeyDown = (event: KeyboardEvent): void => {
        if (event.key === 'Escape') this.dismiss();
    };

    private readonly position = (): void => {
        const anchor = this.host.getBoundingClientRect();
        if (!anchor.width || !anchor.height) {
            this.dismiss();
            return;
        }
        const bubble = this.bubble.getBoundingClientRect();
        const width = this.document.documentElement.clientWidth || this.view?.innerWidth || 0;
        const left = anchor.left + (anchor.width - bubble.width) / 2;
        this.bubble.style.left = `${Math.max(VIEWPORT_MARGIN, Math.min(left, width - bubble.width - VIEWPORT_MARGIN))}px`;
        this.bubble.style.top = `${Math.max(VIEWPORT_MARGIN, anchor.top - bubble.height - ANCHOR_GAP)}px`;
        if (this.host.closest('[data-viewport-tool]')) {
            this.bubble.dataset['viewportTool'] = this.bubble.style.left + ',' + this.bubble.style.top;
        }
    };
}
