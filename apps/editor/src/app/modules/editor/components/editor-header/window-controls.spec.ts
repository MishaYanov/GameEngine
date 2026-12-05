import {TestBed} from '@angular/core/testing';
import {WindowControls} from './window-controls';

const native = vi.hoisted(() => ({
    label: 'main',
    minimize: vi.fn(),
    toggleMaximize: vi.fn(),
    isMaximized: vi.fn(),
    onResized: vi.fn(),
    setDecorations: vi.fn(),
}));
vi.mock('@tauri-apps/api/core', () => ({isTauri: () => true}));
vi.mock('@tauri-apps/api/window', () => ({getCurrentWindow: () => native}));

describe('Windows editor frame', () => {
    beforeEach(() => {
        vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Windows');
        native.label = 'main';
        native.isMaximized.mockResolvedValue(false);
        native.onResized.mockResolvedValue(vi.fn());
        native.setDecorations.mockResolvedValue(undefined);
    });
    afterEach(() => {
        vi.restoreAllMocks();
        vi.clearAllMocks();
    });

    it('routes Close through exit review and restores the system frame when leaving', async () => {
        const release = vi.fn();
        native.onResized.mockResolvedValue(release);
        const fixture = TestBed.createComponent(WindowControls);
        const exit = vi.fn();
        fixture.componentInstance.exitRequested.subscribe(exit);
        await fixture.whenStable();
        await vi.waitFor(() => expect(fixture.componentInstance.active()).toBe(true));
        expect(native.setDecorations).toHaveBeenCalledWith(false);
        const close: HTMLButtonElement = fixture.nativeElement.querySelector('.close');
        close.click();
        expect(exit).not.toHaveBeenCalled();
        fixture.componentRef.setInput('canExit', true);
        fixture.detectChanges();
        close.click();
        expect(exit).toHaveBeenCalledOnce();
        fixture.destroy();
        expect(release).toHaveBeenCalledOnce();
        expect(native.setDecorations).toHaveBeenLastCalledWith(true);
    });

    it('leaves the system frame in place if native controls are unavailable', async () => {
        const release = vi.fn();
        native.onResized.mockResolvedValue(release);
        native.setDecorations.mockRejectedValueOnce(new Error('Unavailable'));
        const fixture = TestBed.createComponent(WindowControls);
        await fixture.whenStable();
        await vi.waitFor(() => expect(release).toHaveBeenCalledOnce());
        expect(fixture.componentInstance.active()).toBe(false);
    });
});
