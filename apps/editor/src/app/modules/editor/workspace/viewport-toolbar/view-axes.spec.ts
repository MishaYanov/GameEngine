import {TestBed} from '@angular/core/testing';
import {ViewAxes} from './view-axes';
import {angles, cubeFaces, direction, directions, turn} from './view-cube';
import {arrange, readLayout} from './palette-layout';

describe('Scene orientation cube', () => {
    it('projects the translated camera, with one front face and nine distinct snap regions', () => {
        const faces = cubeFaces(direction([3, 2, 8], [3, 2, 1]));
        expect(faces.map(face => face.label)).toEqual(['Z']);
        expect(faces[0].tiles.map(tile => tile.key)).toContain('1,1,1');
        expect(faces[0].tiles.find(tile => tile.center)?.action).toEqual({type: 'orient', orientation: 'front'});
        expect(directions).toHaveLength(26);
        expect(new Set(directions.map(item => item.key)).size).toBe(26);
    });

    it('maps diagonal clicks to the native yaw and pitch and keeps pole turns finite', () => {
        const corner = directions.find(item => item.key === '1,1,1')!.action;
        expect(corner).toEqual({type: 'set_view_angles', yaw: -Math.PI / 4,
            pitch: -Math.atan2(1, Math.SQRT2), snap: true});
        expect(turn(angles([0, 1, 0]), 0, -1).pitch).toBeGreaterThan(-Math.PI / 2);
        expect(cubeFaces([0, 1, 0])[0].tiles[0].points).not.toContain('NaN');
    });

    it('distinguishes a click from an orbit drag, including Escape rollback and keyboard turns', async () => {
        const fixture = TestBed.createComponent(ViewAxes);
        fixture.componentRef.setInput('position', [0, 0, 5]);
        fixture.componentRef.setInput('target', [0, 0, 0]);
        await fixture.whenStable();
        const button = fixture.nativeElement.querySelector('button.cube') as HTMLButtonElement;
        button.setPointerCapture = () => {};
        const corner = button.querySelector('[data-direction="1,1,1"]')!;
        const actions: unknown[] = [];
        fixture.componentInstance.move.subscribe(action => actions.push(action));
        const pointer = (type: string, x: number) => new PointerEvent(type, {bubbles: true, pointerId: 1, clientX: x});
        corner.dispatchEvent(pointer('pointerdown', 10));
        button.dispatchEvent(pointer('pointerup', 10));
        expect(actions.at(-1)).toMatchObject({snap: true});
        corner.dispatchEvent(pointer('pointerdown', 10));
        button.dispatchEvent(pointer('pointermove', 30));
        expect(actions.at(-1)).toMatchObject({yaw: -.24, snap: false});
        button.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape'}));
        expect(actions.at(-1)).toEqual(angles([0, 0, 1]));
        button.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight'}));
        expect(actions.at(-1)).toMatchObject({yaw: -Math.PI / 12});
    });
});

describe('Viewport palettes', () => {
    it('keeps tools in bounds, avoids overlap and never hides the View controls', () => {
        const layout = readLayout({view: {mode: 'hide'}, cube: {mode: 'float', position: {x: 999, y: -20}}});
        expect(layout.view).toBeUndefined();
        const size = {width: 90, height: 90};
        const p = arrange({width: 380, height: 190}, {cube: size, view: size, snap: size}, layout);
        expect(p.cube).toEqual({x: 281, y: 9});
        expect(p.view!.x).toBeGreaterThan(p.snap!.x + size.width);
        expect(p.view!.x + size.width).toBeLessThan(p.cube!.x);
    });

    it('preserves manually positioned groups and commits the preview without a jump', () => {
        const area = {width: 900, height: 400};
        const sizes = {cube: {width: 126, height: 122}, view: {width: 170, height: 36}};
        const position = {x: 400, y: 60};
        const fixed = {mode: 'float', position} as const;
        const preview = arrange(area, sizes, {cube: fixed, view: fixed}, 'view');
        expect(preview.cube).toEqual(position);
        expect(preview.view).not.toEqual(position);
        expect(arrange(area, sizes, {cube: fixed, view: {...fixed, position: preview.view}})).toEqual(preview);
    });

    it('leaves oversized and explicitly docked groups in the toolbar', () => {
        const size = {width: 120, height: 36};
        expect(arrange({width: 200, height: 120}, {view: size, cube: {...size, height: 150}},
            {view: {mode: 'dock'}})).toEqual({});
    });
});
