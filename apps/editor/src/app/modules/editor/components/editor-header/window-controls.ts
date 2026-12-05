import {afterNextRender, Component, DestroyRef, inject, input, output, signal} from '@angular/core';
import {isTauri} from '@tauri-apps/api/core';
import {getCurrentWindow} from '@tauri-apps/api/window';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

/** Only replace the native frame while a functioning Windows editor header is mounted. */
@Component({
    selector: 'editor-window-controls',
    imports: [EditorIcon],
    host: {'[hidden]': '!active()', role: 'group', 'aria-label': 'Window controls'},
    template: `
        <button type="button" title="Minimize" aria-label="Minimize window" (click)="minimize()"><editor-icon name="windowMinimize"/></button>
        <button type="button" [title]="maximized() ? 'Restore' : 'Maximize'"
                [attr.aria-label]="maximized() ? 'Restore window' : 'Maximize window'" (click)="toggleSize()">
            <editor-icon [name]="maximized() ? 'windowRestore' : 'windowMaximize'"/>
        </button>
        <button type="button" class="close" title="Close" aria-label="Close editor" [disabled]="!canExit()"
                (click)="exitRequested.emit()"><editor-icon name="close"/></button>
    `,
    styles: [`
        :host { display: flex; flex: none; align-self: stretch; margin: -2px -8px -2px 0; }
        :host([hidden]) { display: none; }
        button { display: grid; place-items: center; width: 44px; min-height: 32px; border: 0; border-radius: 0;
            color: var(--color-text-secondary); background: transparent; --layout-icon-size: 18px; }
        button:enabled:hover { background: var(--color-control-hover); color: var(--color-text); }
        .close:enabled:hover { background: #b42332; color: white; }
        button:disabled { color: var(--color-text-disabled); }
        @media (max-width: 720px) { button {width: 30px} }
    `],
})
export class WindowControls {
    readonly canExit = input(false);
    readonly exitRequested = output<void>();
    readonly active = signal(false);
    protected readonly maximized = signal(false);
    private readonly lifetime = inject(DestroyRef);

    constructor() {
        afterNextRender(() => {
            if (isTauri() && /Windows/i.test(navigator.userAgent)) void this.attach();
        });
    }

    private async attach(): Promise<void> {
        const win = getCurrentWindow();
        if (win.label !== 'main') return;
        let release: (() => void) | undefined;
        this.lifetime.onDestroy(() => {
            release?.();
            if (this.active()) void win.setDecorations(true).catch(() => undefined);
        });
        try {
            const refresh = async () => this.maximized.set(await win.isMaximized());
            await refresh();
            release = await win.onResized(() => void refresh().catch(() => this.fallback()));
            if (this.lifetime.destroyed) { release(); return; }
            await win.setDecorations(false);
            if (this.lifetime.destroyed) { await win.setDecorations(true); return; }
            this.active.set(true);
        } catch {
            release?.();
            this.fallback();
        }
    }

    protected minimize(): void {
        void getCurrentWindow().minimize().catch(() => this.fallback());
    }

    protected toggleSize(): void {
        void getCurrentWindow().toggleMaximize().catch(() => this.fallback());
    }

    private fallback(): void {
        if (!this.active()) return;
        void getCurrentWindow().setDecorations(true).then(() => this.active.set(false)).catch(() => undefined);
    }
}
