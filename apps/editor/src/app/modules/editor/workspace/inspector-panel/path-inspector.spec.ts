import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import {PathInspector} from './path-inspector';
import {distribute, pathSelectionProblem} from './path-placement';
import {exportPath, importPath} from './path-placement-library';
import {pathGeometry} from './path-geometry';

const objects: SceneEntity[] = ['start', 'middle', 'end'].map((key, index) => ({
    key, name: key, renderable: true, model_path: 'models/lamp.glb',
    transform: {position: [index * 2, 0, 0], rotation: [0, 1, 0], scale: [1, 1, 1]},
}));

describe('Path placement', () => {
    it('samples a saved spline by arc length, keeps both open endpoints and closes loops once', () => {
        const route = importPath(exportPath({version: 1, name: 'bend', smooth: true, closed: false,
            points: [[0, 0, 0], [4, 0, 4], [8, 0, 0]]}));
        const line = distribute(route.points, false, 5, route.smooth)!;
        expect(line.positions[0]).toEqual([0, 0, 0]);
        expect(line.positions[1][2]).toBeGreaterThan(line.positions[1][0]);
        expect(line.positions[2]).toEqual([4, 0, 4]);
        expect(line.positions[4]).toEqual([8, 0, 0]);
        const ring = distribute(route.points, true, 6, true)!;
        expect(ring.path.at(-1)).toEqual(ring.path[0]);
        expect(new Set(ring.positions.map(p => p.join(','))).size).toBe(6);
        expect(distribute([[0,0,0],[1,0,0],[1,0,0]], false, 3, true)).toBeNull();
    });

    it('fits solid wall segments to consecutive samples and reports invalid dimensions and slopes', () => {
        const recipe = {kind: 'wall', count: 2, width: 0.5, height: 2, closed: false, smooth: false,
            points: [[0,0,0],[4,0,0],[4,0,4]]} as const;
        expect(pathGeometry(recipe)).toMatchObject({transforms: [
            {position: [2,0,0], rotation: [0,Math.PI / 2,0], scale: [0.5,2,4]},
            {position: [4,0,2], rotation: [0,0,0], scale: [0.5,2,4]},
        ]});
        expect(pathGeometry({...recipe, width: 0})).toContain('dimensions');
        expect(pathGeometry({...recipe, points: [[0,0,0],[0,1,0]]})).toContain('level path');
    });

    it('uses full 3D distance for unequal segments and leaves the loop seam empty', () => {
        expect(distribute([[0, 0, 0], [0, 2, 0], [6, 2, 0]], false, 3)?.positions)
            .toEqual([[0, 0, 0], [2, 2, 0], [6, 2, 0]]);
        expect(distribute([[0, 0, 0], [3, 0, 0], [3, 0, 3], [0, 0, 3]], true, 4)?.positions)
            .toEqual([[0, 0, 0], [3, 0, 0], [3, 0, 3], [0, 0, 3]]);
        expect(distribute([[1, 1, 1], [1, 1, 1]], false, 2)).toBeNull();
        expect(distribute([[0, 0, 0], [1e50, 0, 0]], false, 2)).toBeNull();
        expect(pathSelectionProblem([objects[0], {...objects[1], parent: 'group'}])).toContain('same parent');
    });

    it('previews edited waypoints before applying, cancels changes and resets on scene switches', async () => {
        const fixture = TestBed.createComponent(PathInspector);
        fixture.componentRef.setInput('context', '1:scene');
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('objects', objects);
        const applied = vi.fn();
        fixture.componentInstance.applied.subscribe(applied);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const details = root.querySelector('details')!;
        details.open = true;
        details.dispatchEvent(new Event('toggle'));
        await fixture.whenStable();
        const click = async (label: string) => {
            [...root.querySelectorAll('button')].find(b => b.textContent.trim() === label)!.click();
            await fixture.whenStable();
        };
        await click('Insert after 1');
        const axis = root.querySelector<HTMLInputElement>('input[aria-label="Point 2 Z"]')!;
        axis.focus();
        axis.value = '9';
        axis.dispatchEvent(new Event('input'));
        axis.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}));
        await fixture.whenStable();
        expect(axis.value).toBe('0');
        axis.value = '3';
        axis.dispatchEvent(new Event('input'));
        axis.blur();
        await fixture.whenStable();
        expect(root.querySelectorAll('circle')).toHaveLength(3);
        expect(applied).not.toHaveBeenCalled();
        expect(objects[1].transform.position).toEqual([2, 0, 0]);
        await click('Apply placement');
        expect(applied).toHaveBeenCalledExactlyOnceWith([
            {key: 'start', position: [0, 0, 0]}, {key: 'middle', position: [2, 0, 3]}, {key: 'end', position: [4, 0, 0]},
        ]);
        expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
        fixture.componentRef.setInput('context', '1:other');
        await fixture.whenStable();
        expect(root.querySelectorAll('editor-vector3-field')).toHaveLength(2);
    });
});
