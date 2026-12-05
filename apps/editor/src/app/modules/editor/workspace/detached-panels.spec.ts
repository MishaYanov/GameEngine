import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import {EditorService} from '../../../core/editor/editor.service';
import {DetachedPanels} from './detached-panels';

describe('DetachedPanels', () => {
    const generation = signal(0);
    let root: HTMLElement;
    let panel: HTMLElement;
    let frame: HTMLIFrameElement;
    let popup: Window;
    let panels: DetachedPanels;

    beforeEach(() => {
        TestBed.configureTestingModule({
            providers: [{provide: EditorService, useValue: {workspaceGeneration: generation}}],
        });
        panels = TestBed.inject(DetachedPanels);
        root = document.createElement('section');
        panel = document.createElement('editor-assets-panel');
        root.append(panel, document.createElement('footer'));
        frame = document.createElement('iframe');
        document.body.append(root, frame);
        popup = frame.contentWindow!;
        vi.spyOn(popup, 'close').mockImplementation(() => {});
        vi.spyOn(window, 'open').mockReturnValue(popup);
    });

    afterEach(() => {
        panels.closeAll();
        root.remove();
        frame.remove();
        vi.restoreAllMocks();
    });

    it('moves the live view with its listeners and restores the exact dock position on close', () => {
        const clicked = vi.fn();
        panel.addEventListener('click', clicked);
        panels.toggle('assets', root);
        expect(panels.detached('assets')).toBe(true);
        expect(popup.document.querySelector('editor-assets-panel')).toBe(panel);
        panel.click();
        expect(clicked).toHaveBeenCalledOnce();
        popup.dispatchEvent(new Event('pagehide'));
        expect(root.firstChild).toBe(panel);
        expect(panels.detached('assets')).toBe(false);
    });

    it('syncs density and returns the panel on project replacement', async () => {
        const html = document.documentElement;
        const previous = html.getAttribute('data-density');
        try {
            panels.toggle('assets', root);
            html.setAttribute('data-density', 'comfortable');
            await Promise.resolve();
            expect(popup.document.documentElement.dataset['density']).toBe('comfortable');
            generation.update(value => value + 1);
            TestBed.tick();
            expect(root.firstChild).toBe(panel);
            expect(popup.close).toHaveBeenCalled();
        } finally {
            if (previous === null) html.removeAttribute('data-density');
            else html.setAttribute('data-density', previous);
        }
    });

    it('keeps blocked windows docked with feedback', () => {
        vi.mocked(window.open).mockReturnValue(null);
        panels.toggle('assets', root);
        expect(root.firstChild).toBe(panel);
        expect(panels.notice()).toContain('remains docked');
        expect(panels.detached('assets')).toBe(false);
    });

    it('restricts popup networking and releases the captured native frame', () => {
        const close = vi.fn().mockResolvedValue(undefined);
        TestBed.inject(EditorService).closeDetachedPanel = close;
        panels.toggle('assets', root);
        Object.defineProperty(popup, '__TAURI_INTERNALS__', {
            value: {metadata: {currentWindow: {label: 'editor-panel-7'}}},
        });
        popup.dispatchEvent(new Event('editor-panel-ready'));
        const policy = popup.document.head.querySelector<HTMLMetaElement>('meta[data-panel-policy]');
        expect(policy?.content).toContain("connect-src 'none'");
        popup.dispatchEvent(new Event('pagehide'));
        expect(close).toHaveBeenCalledWith('editor-panel-7');
        expect(root.firstChild).toBe(panel);
    });

    it('does not resurrect a destroyed Angular view', () => {
        panels.toggle('assets', root);
        panel.remove();
        panels.closeAll();
        expect(root.childNodes.length).toBe(1);
        expect(root.firstElementChild?.tagName).toBe('FOOTER');
    });
});
