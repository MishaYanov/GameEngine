import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';
import {PathInspector} from './path-inspector';
import {exportPath, importPath, type NamedPath, PATH_BYTES, savedPaths, storePaths} from './path-placement-library';

const route: NamedPath = {version: 1, name: 'Lantern trail', closed: true, points: [[0,0,0], [0,0,4], [3,0,4]]};
const key = 'game-engine.paths.v1.path-library-spec';
const selection: SceneEntity[] = ['a', 'b', 'c'].map((id, index) => ({
    key: id, name: id, renderable: true, model_path: 'models/post.glb',
    transform: {position: [index, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
}));

describe('Named placement paths', () => {
    afterEach(() => localStorage.removeItem(key));

    it('accepts only bounded, usable local geometry, without entity or command fields', () => {
        expect(importPath(exportPath(route))).toEqual(route);
        for (const invalid of [
            {...route, version: 2}, {...route, objects: ['a']}, {...route, name: '  '}, {...route, closed: 'true'},
            {...route, points: [[1,2,3],[2,3,4]]}, {...route, points: [[0,0,0],[1,0,0],[0,0,0]]},
            {...route, points: [[0,0,0],[1e40,0,0],[2,0,0]]}, {...route, points: [[0,0,0],[null,1,0],[0,0,2]]},
            {...route, points: Array.from({length: 65}, (_, i) => [i,0,0])},
        ]) expect(() => importPath(JSON.stringify(invalid))).toThrow();
        expect(() => importPath('not json')).toThrow();
        expect(() => importPath(' '.repeat(PATH_BYTES) + exportPath(route))).toThrow();
    });

    it('protects concurrent edits and malformed storage', () => {
        storePaths(key, [], [route]);
        expect(() => storePaths(key, [], [])).toThrow(/changed elsewhere/);
        expect(savedPaths(key)).toEqual([route]);
        localStorage.setItem(key, 'corrupt');
        expect(() => storePaths(key, [], [route])).toThrow();
        expect(localStorage.getItem(key)).toBe('corrupt');
    });

    it('loads, saves and regenerates a loop on a new selection only after explicit apply', async () => {
        const scope = signal('path-library-spec');
        TestBed.configureTestingModule({providers: [{provide: WORKSPACE_LAYOUT_SCOPE, useValue: scope}]});
        const fixture = TestBed.createComponent(PathInspector);
        fixture.componentRef.setInput('context', '1:scene');
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('objects', selection);
        const placed = vi.fn();
        fixture.componentInstance.applied.subscribe(placed);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        function expand(panel: HTMLDetailsElement) {
            panel.open = true;
            panel.dispatchEvent(new Event('toggle'));
        }
        expand(root.querySelector('details')!);
        await fixture.whenStable();
        expand(root.querySelector<HTMLDetailsElement>('details details')!);
        const click = async (label: string) => {
            [...root.querySelectorAll('button')].find(button => button.textContent.trim() === label)!.click();
            await fixture.whenStable();
        };
        const text = root.querySelector('textarea')!;
        text.value = exportPath(route);
        text.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        await click('Import to preview');
        expect(localStorage.getItem(key)).toBeNull();
        await click('Save path');
        expect(savedPaths(key)).toEqual([route]);
        const other = selection.map(item => ({...item, key: 'second-' + item.key}));
        fixture.componentRef.setInput('objects', other);
        await fixture.whenStable();
        const picker = root.querySelector('select')!;
        picker.value = route.name;
        picker.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        await click('Preview saved path');
        await click('Export JSON');
        expect(importPath(text.value)).toEqual(route);
        expect(placed).not.toHaveBeenCalled();
        await click('Apply placement');
        expect(placed).toHaveBeenCalledExactlyOnceWith([
            {key: 'second-a', position: [0,0,0]}, {key: 'second-b', position: [0,0,4]},
            {key: 'second-c', position: [Math.fround(2.4),0,Math.fround(3.2)]},
        ]);
        scope.set('another-project');
        fixture.componentRef.setInput('context', '2:scene');
        await fixture.whenStable();
        expect(root.querySelector('select')).toBeNull();
        expect(text.value).toBe('');
        expect(savedPaths(key)).toEqual([route]);
    });
});
