import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import type {Collider} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {PhysicsLayers} from '../../../../core/editor/physics-layers.models';
import type {ComponentTarget} from '../components/component-draft';
import {ColliderInspector} from './collider-inspector';
import {perceptionMask} from './perception-zone';

const layers: PhysicsLayers = {
    layers: [{id: 'trigger', bit: 31, label: 'Trigger'}, {id: 'player', bit: 3, label: 'Player'}],
    ignored_pairs: [[0, 31]],
};
function actor(key: string, membership: number, mask: number): ComponentTarget {
    return {name: key, key, collider: {kind: 'sphere', radius: 1, offset: [0, 0, 0],
        interaction: {layers: membership, mask, sensor: false}}};
}
const player = actor('player', 9, 2 ** 31);

function setup(extra: ComponentTarget[] = []) {
    const policy = signal(layers);
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        snapshot: () => ({project: {physics_layers: policy()}}),
    }}]});
    const fixture = TestBed.createComponent(ColliderInspector);
    fixture.componentRef.setInput('ownerKey', 'watch');
    fixture.componentRef.setInput('editable', true);
    fixture.componentRef.setInput('targets', [
        {key: 'watch', name: 'Watch'}, player, actor('companion', 8, 2 ** 31), actor('crate', 1, 2 ** 31), ...extra,
    ]);
    fixture.componentRef.setInput('collider', {kind: 'box', half_extents: [1, 1, 1], offset: [0, 1, 0]});
    const changes: Collider[] = [];
    const committed = vi.fn();
    fixture.componentInstance.colliderChanged.subscribe(value => changes.push(value));
    fixture.componentInstance.editCommitted.subscribe(committed);
    fixture.detectChanges();
    const root = fixture.nativeElement as HTMLElement;
    const button = (text: string) => [...root.querySelectorAll('button')].find(node => node.textContent?.trim() === text)!;
    button('Preview perception zone').click();
    fixture.detectChanges();
    return {root, fixture, button, policy, changes, committed};
}

describe('Perception zone', () => {
    it('reuses a sensor with the new local offset and reciprocal detection mask', async () => {
        const {root, fixture, button, changes} = setup([{key: 'template', name: 'Template', collider: {
            kind: 'sphere', radius: 11, offset: [99, 0, 0], interaction: {layers: 2 ** 31, mask: 123, sensor: true},
        }}]);
        const picker = root.querySelector('editor-perception-zone editor-search-picker')!;
        picker.querySelector('input')!.click();
        await fixture.whenStable();
        picker.querySelector<HTMLElement>('[role=option]')!.click();
        await fixture.whenStable();
        expect(changes).toEqual([]);
        button('Apply zone').click();
        expect(changes).toEqual([{kind: 'sphere', radius: 11, offset: [0, 1, 0],
            interaction: {sensor: true, layers: 2 ** 31, mask: 8}}]);
    });

    it('uses reciprocal masks and the actual matrix, including unsigned high bits', () => {
        expect(perceptionMask(31, player, layers)).toBe(8);
        expect(perceptionMask(3, player, layers)).toBe(0);
        expect(perceptionMask(3, actor('high', 2 ** 31, 8), layers)).toBe(2 ** 31);
        expect(perceptionMask(31, {...player, collision_enabled: false}, layers)).toBe(0);
    });

    it('previews eligible colliders and applies one complete sensor edit with the local offset', async () => {
        const {root, fixture, button, changes, committed} = setup();
        const panel = root.querySelector('editor-perception-zone')!;
        expect(panel.textContent).toContain('game.entered("watch", "player")');
        expect(panel.textContent).toContain('companion');
        expect(panel.textContent).not.toContain('crate');
        const input = panel.querySelector<HTMLInputElement>('input[inputmode="decimal"]')!;
        input.value = '7.5';
        input.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        expect(changes).toEqual([]);
        const report = await axe.run(panel, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(issue => issue.id)).toEqual([]);
        button('Apply zone').click();
        expect(committed).toHaveBeenCalledOnce();
        expect(changes).toEqual([{kind: 'sphere', radius: 7.5, offset: [0, 1, 0],
            interaction: {sensor: true, layers: 2 ** 31, mask: 8}}]);
    });

    it('disables blocked pairs, rejects invalid radii and discards previews on a context switch', () => {
        const {root, fixture, policy, button, changes} = setup();
        policy.set({...layers, ignored_pairs: [[0, 31], [3, 31]]});
        fixture.detectChanges();
        expect(button('Apply zone').disabled).toBe(true);
        policy.set(layers);
        const field = root.querySelector<HTMLInputElement>('editor-perception-zone input[inputmode="decimal"]')!;
        field.value = '-1';
        field.dispatchEvent(new Event('input'));
        fixture.detectChanges();
        expect(button('Apply zone').disabled).toBe(true);
        fixture.componentRef.setInput('contextKey', 'scene:2');
        fixture.detectChanges();
        expect(root.querySelector('editor-perception-zone')).toBeNull();
        expect(changes).toEqual([]);
    });
});
