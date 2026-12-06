import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import {BatchMeshSetup} from './batch-mesh-setup';

describe('Bulk Mesh Setup', () => {
    const mesh: SceneEntity = {
        key: 'arch', name: 'Arch', model_path: 'models/castle.glb', renderable: true,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
    };

    it('requests reviewed material and collider choices together', async () => {
        const fixture = TestBed.createComponent(BatchMeshSetup);
        const pillar: SceneEntity = {...mesh, key: 'pillar', collider: {kind: 'sphere', radius: 1, offset: [0, 0, 0]}};
        fixture.componentRef.setInput('objects', [mesh, pillar]);
        fixture.componentRef.setInput('editable', true);
        const applied = vi.fn();
        fixture.componentInstance.applied.subscribe(applied);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const apply = root.querySelector<HTMLButtonElement>('button')!;
        expect(apply.disabled).toBe(true);
        expect(root.textContent).toContain('Fit missing box colliders (1)');
        for (const option of root.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')) option.click();
        await fixture.whenStable();
        const color = root.querySelector<HTMLInputElement>('input[type="color"]')!;
        color.value = '#ff8000';
        color.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        apply.click();
        expect(applied).toHaveBeenCalledExactlyOnceWith({base_color: [1, 128 / 255, 0], add_missing_colliders: true});
    });

    it('blocks unsupported selections before any edit can be sent', async () => {
        const fixture = TestBed.createComponent(BatchMeshSetup);
        fixture.componentRef.setInput('objects', [mesh, {...mesh, key: 'hidden', renderable: false}]);
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        expect(root.querySelector('fieldset')?.disabled).toBe(true);
        expect(root.querySelector('button')).toBeNull();
    });
});
