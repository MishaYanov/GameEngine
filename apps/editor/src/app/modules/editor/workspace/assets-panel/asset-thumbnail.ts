import {afterNextRender, Component, DestroyRef, effect, ElementRef, inject, Injectable, input, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {EditorIcon, type EditorIconName} from '../../../../shared/icons/editor-icon';

interface Request {
    readonly key: string;
    readonly path: string;
    readonly material: boolean;
    readonly orbit?: readonly [number, number];
    readonly listeners: Set<(value: string | null) => void>;
}

/** Each visible tile subscribes to one bounded, session-local queue. Leaving a folder
 * drops queued work. Refreshing the catalog advances the cache namespace. */
@Injectable()
export class AssetThumbnails {
    private readonly editor = inject(EditorService);
    private readonly detailCache = new Map<string, string | null>();
    private readonly cache = new Map<string, string | null>();
    private readonly pending = new Map<string, Request>();
    private running = false;
    private readonly versions = new WeakMap<object, number>();
    private version = 0;

    subscribe(path: string, material: boolean, notify: (value: string | null) => void, orbit?: readonly [number, number]): () => void {
        const catalog = this.editor.modelAssets();
        if (catalog && !this.versions.has(catalog)) this.versions.set(catalog, ++this.version);
        const key = JSON.stringify([this.editor.workspaceGeneration(), catalog && this.versions.get(catalog), path, material, orbit]);
        const cache = orbit ? this.detailCache : this.cache;
        if (cache.has(key)) {
            const value = cache.get(key) ?? null;
            cache.delete(key);
            cache.set(key, value);
            notify(value);
            return () => {};
        }
        const request = this.pending.get(key) ?? {key, path, material, orbit, listeners: new Set<(value: string | null) => void>()};
        request.listeners.add(notify);
        this.pending.set(key, request);
        void this.pump();
        return () => {
            request.listeners.delete(notify);
            if (!request.listeners.size && this.pending.get(key) === request) this.pending.delete(key);
        };
    }

    private nextRequest(): Request {
        for (const request of this.pending.values()) {
            if (request.orbit) return request;
        }
        return this.pending.values().next().value!;
    }

    private async pump(): Promise<void> {
        if (this.running) return;
        this.running = true;
        try {
            while (this.pending.size) {
                // Prioritize inspection over thumbnails for the rest of a large folder.
                const request = this.nextRequest();
                let value: string | null = null;
                try {
                    value = await this.editor.assetThumbnail(request.path, request.material, request.orbit);
                } catch {
                    // A missing, stale or unsupported asset keeps its type icon and all normal actions.
                }
                if (this.pending.get(request.key) !== request) continue;
                this.pending.delete(request.key);
                const cache = request.orbit ? this.detailCache : this.cache;
                cache.set(request.key, value);
                if (cache.size > (request.orbit ? 12 : 96)) cache.delete(cache.keys().next().value!);
                for (const listen of request.listeners) listen(value);
            }
        } finally {
            this.running = false;
        }
    }
}

@Component({
    selector: 'editor-asset-thumbnail',
    imports: [EditorIcon],
    host: {'aria-hidden': 'true'},
    template: `
        @if (image(); as source) {
            <img [src]="source" alt="" draggable="false" decoding="async"/>
        } @else {
            <editor-icon [name]="icon()"/>
        }
    `,
    styles: `
        :host { display: grid; place-items: center; pointer-events: none; }
        img { width: 100%; height: 100%; object-fit: contain; min-height: 0; min-width: 0; }
    `,
})
export class AssetThumbnail {
    readonly path = input.required<string>();
    readonly icon = input.required<EditorIconName>();
    readonly material = input(false);
    private readonly visible = signal(false);
    protected readonly image = signal<string | null>(null);

    constructor() {
        const host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
        const destroy = inject(DestroyRef);
        const queue = inject(AssetThumbnails);
        const editor = inject(EditorService);
        afterNextRender(() => {
            if (typeof IntersectionObserver === 'undefined') {
                this.visible.set(true);
                return;
            }
            const observer = new IntersectionObserver(entries => this.visible.set(entries.at(-1)?.isIntersecting === true),
                // Keep the observation root with the drawer when it moves to a secondary window.
                {root: host.closest('.app-drawer'), rootMargin: '80px'});
            observer.observe(host);
            destroy.onDestroy(() => observer.disconnect());
        });
        effect(cleanup => {
            this.image.set(null);
            if (!this.visible() || !editor.capabilities()?.asset_thumbnails) return;
            cleanup(queue.subscribe(this.path(), this.material(), value => this.image.set(value)));
        });
    }
}
