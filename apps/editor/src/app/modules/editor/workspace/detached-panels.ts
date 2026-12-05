import {DestroyRef, effect, inject, Injectable, signal, untracked} from '@angular/core';
import {EditorService} from '../../../core/editor/editor.service';
import type {WorkspaceDock} from './workspace-layout-preferences';

const panels = {
    assets: ['editor-assets-panel', 'Assets', 820],
    hierarchy: ['scene-entities-panel', 'Hierarchy', 380],
    details: ['app-drawer.workspace-authoring-drawer', 'Details', 440],
} as const;

interface DetachedPanel {
    readonly panel: HTMLElement;
    readonly anchor: Comment;
    readonly release: () => void;
}

// WebView2 closes its child view on window.close(), but the native frame still
// belongs to Tauri. Capture its unique label while the child is reachable.
function nativeLabel(popup: Window): string | undefined {
    const child = popup as Window & {
        __TAURI_INTERNALS__?: {metadata?: {currentWindow?: {label?: string}}};
    };
    const label = child.__TAURI_INTERNALS__?.metadata?.currentWindow?.label;
    return label?.startsWith('editor-panel-') ? label : undefined;
}

@Injectable({providedIn: 'root'})
export class DetachedPanels {
    private readonly editor = inject(EditorService);
    private readonly active = signal<ReadonlyMap<WorkspaceDock, DetachedPanel>>(new Map());
    readonly notice = signal<string | null>(null);

    constructor() {
        let generation = this.editor.workspaceGeneration();
        effect(() => {
            const next = this.editor.workspaceGeneration();
            if (generation !== next) untracked(() => this.closeAll());
            generation = next;
        });
        inject(DestroyRef).onDestroy(() => this.closeAll());
    }

    detached(kind: WorkspaceDock): boolean {
        return this.active().has(kind);
    }

    toggle(kind: WorkspaceDock, root: HTMLElement): void {
        this.notice.set(null);
        if (this.detached(kind)) {
            this.dock(kind);
            return;
        }
        const [selector, title, width] = panels[kind];
        const panel = root.querySelector<HTMLElement>(selector);
        if (!panel || panel.hidden) {
            this.notice.set(`Show ${title} before opening it in a separate window.`);
            return;
        }
        const anchor = document.createComment(`${title} dock`);
        let popup: Window | null = null;
        let label: string | undefined;
        const rememberLabel = () => {
            if (popup) label ??= nativeLabel(popup);
        };
        let release = () => {};
        const close = () => {
            rememberLabel();
            popup?.removeEventListener('editor-panel-ready', rememberLabel);
            if (!label) {
                popup?.close();
                return;
            }
            void this.editor.closeDetachedPanel(label).catch(() => {
                popup?.close();
                this.notice.set(`Close the remaining ${title} window manually.`);
            });
        };
        try {
            popup = window.open('about:blank', '_blank', `popup,width=${width},height=680`);
            if (!popup || popup.closed) throw new Error('Window blocked');
            popup.addEventListener('editor-panel-ready', rememberLabel);
            rememberLabel();
            const target = popup.document;
            // WebView2 shares custom-protocol handlers with the opener. Block IPC fetches
            // here so only the original Angular listeners can use the main window bridge.
            if (!target.head.querySelector('meta[data-panel-policy]')) {
                const policy = target.createElement('meta');
                policy.dataset['panelPolicy'] = '';
                policy.httpEquiv = 'Content-Security-Policy';
                policy.content = "connect-src 'none'; script-src 'none'; frame-src 'none'; object-src 'none'; form-action 'none'; base-uri 'none'";
                target.head.prepend(policy);
            }
            target.title = `${title} — Game Engine`;
            target.body.id = 'detached-workspace';
            const button = target.createElement('button');
            button.type = 'button';
            button.textContent = `Dock ${title}`;
            const dock = () => this.dock(kind);
            button.addEventListener('click', dock);
            const disconnect = mirrorStyles(document, target);
            release = disconnect;
            panel.before(anchor);
            target.body.append(button, panel);
            popup.addEventListener('pagehide', dock);
            // Window managers can destroy the native view without a pagehide event.
            const poll = window.setInterval(() => {
                if (popup && !popup.closed) rememberLabel();
                if (popup?.closed || !anchor.isConnected || !panel.isConnected || panel.hidden ||
                    panel.classList.contains('workspace-authoring-hidden')) dock();
            }, 300);
            release = () => {
                window.clearInterval(poll);
                disconnect();
                popup?.removeEventListener('pagehide', dock);
            };
            this.active.update(active => new Map(active).set(kind, {panel, anchor, release: () => {
                release();
                close();
            }}));
        } catch {
            if (anchor.parentNode) anchor.replaceWith(panel);
            release();
            close();
            this.notice.set(`Could not open a separate ${title} window. The panel remains docked.`);
        }
    }

    closeAll(): void {
        for (const kind of this.active().keys()) this.dock(kind);
        this.notice.set(null);
    }

    private dock(kind: WorkspaceDock): void {
        const opened = this.active().get(kind);
        if (!opened) return;
        const remaining = new Map(this.active());
        remaining.delete(kind);
        this.active.set(remaining);
        const {anchor, panel, release} = opened;
        // Angular may already have removed this view after a workspace mode switch.
        if (panel.parentNode) anchor.replaceWith(panel);
        else anchor.remove();
        release();
    }
}

function mirrorStyles(source: Document, target: Document): () => void {
    const theme = () => {
        for (const [from, to] of [[source.documentElement, target.documentElement], [source.body, target.body]]) {
            const names = new Set([...from.getAttributeNames(), ...to.getAttributeNames()]);
            for (const name of names) {
                if (!['class', 'style', 'lang', 'dir'].includes(name) && !name.startsWith('data-')) continue;
                const value = from.getAttribute(name);
                if (value === null) to.removeAttribute(name);
                else to.setAttribute(name, value);
            }
        }
    };
    const copies = new Map<HTMLElement, HTMLElement>();
    const styles = (changes: MutationRecord[] = []) => {
        const sheets = 'style, link[rel="stylesheet"]';
        for (const [original, copy] of copies) {
            if (!original.isConnected || changes.some(change => original.contains(change.target))) {
                copy.remove();
                copies.delete(original);
            }
        }
        let previous = target.head.querySelector<HTMLElement>('meta[http-equiv="Content-Security-Policy"]');
        for (const original of Array.from(source.head.querySelectorAll<HTMLElement>(sheets))) {
            let clone = copies.get(original);
            if (!clone) {
                clone = original.cloneNode(true) as HTMLElement;
                if (original.nonce) clone.nonce = original.nonce;
                if (original instanceof HTMLLinkElement) clone.setAttribute('href', original.href);
                copies.set(original, clone);
            }
            const next: ChildNode | null = previous ? previous.nextSibling : target.head.firstChild;
            if (clone !== next) target.head.insertBefore(clone, next);
            previous = clone;
        }
    };
    theme();
    styles();
    const attributes = new MutationObserver(theme);
    attributes.observe(source.documentElement, {attributes: true});
    attributes.observe(source.body, {attributes: true});
    const head = new MutationObserver(styles);
    head.observe(source.head, {childList: true, subtree: true, characterData: true, attributes: true});
    return () => {
        attributes.disconnect();
        head.disconnect();
    };
}
