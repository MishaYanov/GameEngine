import {ComponentFixture, TestBed} from '@angular/core/testing';

import {EditorFooter} from './editor-footer';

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
