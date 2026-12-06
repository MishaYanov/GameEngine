import {ComponentFixture, TestBed} from '@angular/core/testing';

import {DEFAULT_VIEWPORT_SETTINGS} from '../../../../core/editor/viewport-editor.models';
import {EditorFooter, sceneToolHint} from './editor-footer';

describe('EditorFooter', () => {
    let component: EditorFooter;
    let fixture: ComponentFixture<EditorFooter>;

    beforeEach(async () => {
        await TestBed.configureTestingModule({
            imports: [EditorFooter],
        }).compileComponents();

        fixture = TestBed.createComponent(EditorFooter);
        component = fixture.componentInstance;
        await fixture.whenStable();
    });

    it('keeps the current mode and selection beside contextual shortcuts', async () => {
        expect(component).toBeTruthy();
        expect(fixture.nativeElement.textContent).toContain('Edit');
        fixture.componentRef.setInput('playing', true);
        fixture.componentRef.setInput('selectionCount', 2);
        fixture.componentRef.setInput('hint', 'Esc releases input');
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).toContain('Play mode');
        expect(fixture.nativeElement.textContent).toContain('2 selected');
        expect(fixture.nativeElement.textContent).toContain('Esc releases input');
    });

    it('reports only available measurements from a visible viewport', async () => {
        fixture.componentRef.setInput('viewport', {visible: true, triangles: 120, gpu_time_ms: null});
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).toContain('120 triangles');
        expect(fixture.nativeElement.textContent).not.toContain('GPU');
        fixture.componentRef.setInput('viewport', {visible: true, triangles: 240, gpu_time_ms: 8.24});
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).toContain('GPU 8.2 ms');
        fixture.componentRef.setInput('viewport', {visible: false});
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).not.toContain('triangles');
    });
});

describe('Scene status hints', () => {
    const settings = DEFAULT_VIEWPORT_SETTINGS;
    it('shows tool-specific gestures, snap amounts and the correct isolation action', () => {
        expect(sceneToolHint({gesture: null, settings: {...settings, tool: 'hand'}}, true, null)).toContain('Left drag Pan');
        const hint = sceneToolHint({gesture: null, isolated_roots: ['tower'],
            settings: {...settings, tool: 'rotate', snap: true, rotation_snap_degrees: 15}}, true, null);
        expect(hint).toContain('Snap 15°');
        expect(hint).toContain('Exit isolation');
    });

    it('reports rotation in degrees during a drag and leaves flight instructions available', () => {
        const hint = sceneToolHint({gesture: 'rotate', settings: {...settings, tool: 'rotate'},
            transform_preview: {key: 'tower', transform: {position: [99, 0, 0], rotation: [0, Math.PI / 2, 0], scale: [1, 1, 1]}}},
            true, null);
        expect(hint).toContain('90.00');
        expect(hint).not.toContain('99.00');
        expect(hint).toContain('Esc Cancel');
        expect(sceneToolHint({gesture: 'fly', settings}, false, null)).toContain('WASD');
    });
});
