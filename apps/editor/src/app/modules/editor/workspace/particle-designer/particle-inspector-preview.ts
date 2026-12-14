import {afterNextRender, Component, DestroyRef, effect, ElementRef, inject, input, signal, untracked} from '@angular/core';
import type {ParticleEmitterSettings} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {ParticlePreviewCanvas} from './particle-preview-canvas';

@Component({
    selector: 'editor-particle-inspector-preview',
    imports: [EditorIcon, ParticlePreviewCanvas],
    template: `
        <button type="button" [attr.aria-expanded]="expanded()" (click)="expanded.set(!expanded())">
            <editor-icon [name]="expanded() ? 'close' : 'play'"/>
            {{ expanded() ? 'Close preview' : 'Preview particles' }}
        </button>
        @if (expanded()) {
            <editor-particle-preview [settings]="settings()" [sprite]="sprite()" [restart]="restart()"
                                     [running]="running() && visible()"/>
            <div role="group" aria-label="Particle preview playback">
                <button type="button" (click)="running.set(!running())">{{ running() ? 'Pause preview' : 'Resume preview' }}</button>
                <button type="button" (click)="replay()">Restart preview</button>
            </div>
            <small>Local motion preview · Scene collisions excluded</small>
            @if (message()) { <small role="status">{{ message() }}</small> }
        }
    `,
    styles: `
        :host { display: grid; gap: var(--space-1); min-width: 0; }
        editor-particle-preview { --particle-preview-height: 12rem; }
        div { display: flex; flex-wrap: wrap; gap: var(--space-1); }
        button { display: inline-flex; align-items: center; justify-content: center; gap: var(--space-1);
            min-height: var(--layout-control-height); border: 1px solid var(--color-border-strong);
            border-radius: var(--radius-sm); background: var(--color-control); color: var(--color-text);
            font: inherit; font-size: var(--font-size-sm); }
        button:hover { background: var(--color-control-hover); }
        small { color: var(--color-text-secondary); font-size: var(--font-size-xs); }
    `,
})
export class ParticleInspectorPreview {
    readonly settings = input.required<ParticleEmitterSettings>();
    protected readonly expanded = signal(false);
    protected readonly running = signal(true);
    protected readonly visible = signal(false);
    protected readonly restart = signal(0);
    protected readonly sprite = signal<Blob | null>(null);
    protected readonly message = signal('');

    constructor() {
        const editor = inject(EditorService);
        const host = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
        const lifetime = inject(DestroyRef);
        afterNextRender(() => {
            if (typeof IntersectionObserver === 'undefined') {
                this.visible.set(true);
                return;
            }
            const observer = new IntersectionObserver(entries => this.visible.set(entries.at(-1)?.isIntersecting === true),
                {root: host.closest('.app-drawer')});
            observer.observe(host);
            lifetime.onDestroy(() => observer.disconnect());
        });
        effect(cleanup => {
            this.sprite.set(null);
            this.message.set('');
            const id = this.expanded() && this.settings().sprite_asset_id;
            if (!id) return;
            const snapshot = editor.snapshot();
            if (!snapshot || snapshot.mode !== 'edit') return;
            let current = true;
            cleanup(() => { current = false; });
            void untracked(() => editor.particleSprite(id, editor.workspaceGeneration(), snapshot.revision)).then(sprite => {
                if (current) this.sprite.set(sprite);
            }, () => {
                if (current) this.message.set('Sprite unavailable. Check the PNG in project assets.');
            });
        });
    }

    protected replay(): void {
        this.restart.update(value => value + 1);
        this.running.set(true);
    }
}
