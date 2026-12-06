import {TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {AssetPreview} from './asset-preview';
import {AssetThumbnails} from './asset-thumbnail';

describe('Selected asset preview', () => {
    async function setup() {
        const assetThumbnail = vi.fn().mockResolvedValue('data:image/png;base64,AA==');
        TestBed.configureTestingModule({providers: [
            AssetThumbnails,
            {provide: EditorService, useValue: {assetThumbnail, modelAssets: () => null, workspaceGeneration: () => 1}},
        ]});
        const fixture = TestBed.createComponent(AssetPreview);
        fixture.componentRef.setInput('path', 'tower.glb');
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const button = (label: string) => [...root.querySelectorAll('button')].find(item =>
            (item.getAttribute('aria-label') ?? item.textContent.trim()) === label)!;
        return {fixture, root, button, assetThumbnail};
    }

    it('orbits the saved mesh and material independently of the Scene camera, then resets on selection', async () => {
        const {fixture, root, button, assetThumbnail} = await setup();
        expect(assetThumbnail).toHaveBeenLastCalledWith('tower.glb', false, [0, 0]);
        button('Rotate left').click();
        button('Tilt down').click();
        await fixture.whenStable();
        expect(assetThumbnail).toHaveBeenLastCalledWith('tower.glb', false, [330, 15]);
        button('Material').click();
        await fixture.whenStable();
        expect(assetThumbnail).toHaveBeenLastCalledWith('tower.glb', true, [330, 15]);
        expect(root.querySelector('img')?.alt).toContain('material');
        fixture.componentRef.setInput('path', 'gate.glb');
        await fixture.whenStable();
        expect(assetThumbnail).toHaveBeenLastCalledWith('gate.glb', true, [0, 0]);
    });

    it('drops pending intermediate angles and reuses a previous view from the bounded cache', async () => {
        const {fixture, root, button, assetThumbnail} = await setup();
        let finish!: (value: string) => void;
        assetThumbnail.mockImplementationOnce(() => new Promise(resolve => finish = resolve));
        for (let i = 0; i < 3; i++) {
            button('Rotate right').click();
            await fixture.whenStable();
        }
        expect(assetThumbnail).toHaveBeenCalledTimes(2);
        finish('data:image/png;base64,stale');
        await vi.waitFor(() => expect(assetThumbnail).toHaveBeenLastCalledWith('tower.glb', false, [90, 0]));
        await fixture.whenStable();
        expect(root.querySelector('img')?.src).not.toContain('stale');
        button('Reset preview').click();
        await fixture.whenStable();
        expect(assetThumbnail).toHaveBeenCalledTimes(3);
        expect(root.querySelector('output')?.textContent).toContain('0° / 0°');
    });
});
