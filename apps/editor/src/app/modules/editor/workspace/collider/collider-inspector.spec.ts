import {ComponentFixture, TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import type {Collider} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {ColliderInspector} from './collider-inspector';
import {changeColliderInteraction, defaultCollider, type ColliderInteractionChange} from './collider';

describe('ColliderInspector', () => {
    let fixture: ComponentFixture<ColliderInspector>;
    const sphere: Collider = {kind: 'sphere', radius: 0.5, offset: [0, 0, 0]};

    beforeEach(async () => {
        fixture = TestBed.createComponent(ColliderInspector);
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('collider', sphere);
        fixture.componentRef.setInput('contextKey', '1:main:player');
        await fixture.whenStable();
    });

    function radius(): HTMLInputElement {
        return fixture.nativeElement.querySelector('[aria-label="Collider Radius"]');
    }

    function change(raw: string): void {
        radius().dispatchEvent(new FocusEvent('focus'));
        radius().value = raw;
        radius().dispatchEvent(new Event('input'));
    }

    it('preserves incomplete text and cancels on invalid blur', async () => {
        const changes: Collider[] = [];
        let cancelled = 0;
        let committed = 0;
        fixture.componentInstance.colliderChanged.subscribe(value => changes.push(value));
        fixture.componentInstance.editCancelled.subscribe(() => cancelled++);
        fixture.componentInstance.editCommitted.subscribe(() => committed++);
        change('1e-');
        await fixture.whenStable();
        expect(radius().value).toBe('1e-');
        expect(radius().getAttribute('aria-invalid')).toBe('true');
        expect(changes).toEqual([]);
        radius().dispatchEvent(new FocusEvent('blur'));
        await fixture.whenStable();
        expect(cancelled).toBe(1);
        expect(committed).toBe(0);
        expect(radius().value).toBe('0.50');
    });

    it('rejects underflow and nonpositive sizes and commits a corrected decimal with Enter', async () => {
        const changes: Collider[] = [];
        let committed = 0;
        fixture.componentInstance.colliderChanged.subscribe(value => changes.push(value));
        fixture.componentInstance.editCommitted.subscribe(() => committed++);
        for (const raw of ['1e-50', '0', '-2']) change(raw);
        expect(changes).toEqual([]);
        change('1.1');
        radius().dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
        radius().dispatchEvent(new FocusEvent('blur'));
        expect(changes).toEqual([{...sphere, radius: 1.1}]);
        expect(committed).toBe(1);
    });

    it('keeps collider radius focused after Enter and displays the accepted value to two decimals', async () => {
        const field = radius();
        fixture.componentInstance.colliderChanged.subscribe(value => fixture.componentRef.setInput('collider', value));
        field.focus();
        for (const [raw, shown] of [['0.23456', '0.23'], ['1.34567', '1.35']]) {
            field.value = raw;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            await fixture.whenStable();
            field.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
            await fixture.whenStable();
            expect(field.ownerDocument.activeElement).toBe(field);
            expect(field.value).toBe(shown);
            expect(field.title).toBe(shown);
        }
    });

    it('cancels Escape once and restores authoritative shape after a rejected choice', async () => {
        let cancelled = 0;
        const shapes: string[] = [];
        fixture.componentInstance.editCancelled.subscribe(() => cancelled++);
        fixture.componentInstance.shapeChanged.subscribe(kind => shapes.push(kind));
        change('2');
        radius().dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
        radius().dispatchEvent(new FocusEvent('blur'));
        expect(cancelled).toBe(1);
        const select: HTMLSelectElement = fixture.nativeElement.querySelector('select');
        select.value = 'box';
        select.dispatchEvent(new Event('change'));
        expect(shapes).toEqual(['box']);
        expect(select.value).toBe('sphere');
    });

    it('offers an oriented box and shows its local dimensions after confirmation', async () => {
        const select: HTMLSelectElement = fixture.nativeElement.querySelector('select');
        const shapes: string[] = [];
        fixture.componentInstance.shapeChanged.subscribe(kind => shapes.push(kind));
        select.value = 'oriented_box';
        select.dispatchEvent(new Event('change'));
        expect(shapes).toEqual(['oriented_box']);
        fixture.componentRef.setInput('collider', {kind: 'oriented_box', offset: [0, 0, 0], half_extents: [1, 2, 3]});
        await fixture.whenStable();
        expect(select.value).toBe('oriented_box');
        const extent = fixture.nativeElement.querySelector('[aria-label="Collider Half extents Y"]');
        expect(extent.value).toBe('2.00');
    });

    it('adds, rotates, and removes compound parts through complete authoring edits', async () => {
        fixture.componentRef.setInput('collider', defaultCollider('compound'));
        fixture.componentInstance.colliderChanged.subscribe(value => fixture.componentRef.setInput('collider', value));
        let committed = 0;
        fixture.componentInstance.editCommitted.subscribe(() => committed++);
        const button = (label: string) => Array.from<HTMLButtonElement>(fixture.nativeElement.querySelectorAll('button'))
            .find(control => control.textContent.trim() === label)!;
        await fixture.whenStable();
        expect(button('Remove Part').disabled).toBe(true);
        button('Add Box').click();
        await fixture.whenStable();
        const rotation = fixture.nativeElement.querySelector('[aria-label="Part rotation Y (°)"]');
        rotation.value = '90';
        rotation.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        rotation.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
        const compound = fixture.componentInstance.collider();
        if (compound?.kind !== 'compound') throw new Error('Expected compound collider');
        expect(compound.parts[1]).toMatchObject({rotation: [0, Math.PI / 2, 0]});
        button('Remove Part').click();
        await fixture.whenStable();
        expect(button('Remove Part').disabled).toBe(true);
        expect(committed).toBe(3);
    });

    it('clears drafts on context replacement and disables all authoring fields', async () => {
        change('-');
        fixture.componentRef.setInput('contextKey', '2:main:player');
        fixture.componentRef.setInput('collider', {...sphere, radius: 3});
        await fixture.whenStable();
        expect(radius().value).toBe('3.00');
        expect(radius().getAttribute('aria-invalid')).toBeNull();
        fixture.componentRef.setInput('editable', false);
        await fixture.whenStable();
        expect([...fixture.nativeElement.querySelectorAll('input,select')].every(element => (element as HTMLInputElement).disabled)).toBe(true);
    });

    it.each([sphere, defaultCollider('box')!, defaultCollider('oriented_box')!, defaultCollider('compound')!])('has accessible controls for $kind', async value => {
            fixture.componentRef.setInput('collider', value);
            await fixture.whenStable();
            fixture.nativeElement.querySelector('details').open = true;
            const report = await axe.run(fixture.nativeElement, {rules: {'color-contrast': {enabled: false}}});
            expect(report.violations.map(violation => violation.id)).toEqual([]);
    });

    it('shows legacy blocking defaults and emits one unsigned layer intent without optimistic changes', async () => {
        const changes: ColliderInteractionChange[] = [];
        fixture.componentInstance.interactionChanged.subscribe(value => changes.push(value));
        const mode: HTMLSelectElement = fixture.nativeElement.querySelectorAll('select')[1];
        const member: HTMLInputElement = fixture.nativeElement.querySelector('[aria-label="Belongs to layer 1"]');
        const top: HTMLInputElement = fixture.nativeElement.querySelector('[aria-label="Belongs to layer 32"]');
        const mask: HTMLInputElement = fixture.nativeElement.querySelector('[aria-label="Detects layer 32"]');
        expect(mode.value).toBe('blocking');
        expect(member.checked).toBe(true);
        expect(top.checked).toBe(false);
        expect(mask.checked).toBe(true);
        mode.value = 'sensor';
        mode.dispatchEvent(new Event('change'));
        expect(mode.value).toBe('blocking');
        top.checked = true;
        top.dispatchEvent(new Event('change'));
        expect(top.checked).toBe(false);
        expect(changes).toEqual([
            {kind: 'sensor', sensor: true},
            {kind: 'layer', field: 'layers', bit: 31, enabled: true},
        ]);
        fixture.componentRef.setInput('collider', {...sphere, interaction: {sensor: true, layers: 0x80000001, mask: 0}});
        await fixture.whenStable();
        expect(mode.value).toBe('sensor');
        expect(top.checked).toBe(true);
        expect(mask.checked).toBe(false);
    });

    it('hides interaction controls without a collider and resets them across contexts', async () => {
        fixture.componentRef.setInput('collider', {...sphere, interaction: {sensor: true, layers: 0, mask: 0}});
        await fixture.whenStable();
        fixture.componentRef.setInput('contextKey', '2:other:player');
        fixture.componentRef.setInput('collider', sphere);
        await fixture.whenStable();
        expect(fixture.nativeElement.querySelectorAll('select')[1].value).toBe('blocking');
        fixture.componentRef.setInput('collider', null);
        await fixture.whenStable();
        expect(fixture.nativeElement.querySelector('details')).toBeNull();
    });

    it('exposes accessible bulk controls, empty-group feedback and read-only behavior', async () => {
        const changes: ColliderInteractionChange[] = [];
        fixture.componentInstance.interactionChanged.subscribe(value => changes.push(value));
        const buttons = () => [...fixture.nativeElement.querySelectorAll('.filter-actions button')] as HTMLButtonElement[];
        expect(buttons().map(button => button.getAttribute('aria-label'))).toEqual([
            'Belong to all layers', 'Belong to no layers', 'Detect all layers', 'Detect no layers',
        ]);
        buttons()[3].click();
        expect(changes).toEqual([{kind: 'filter', field: 'mask', value: 0}]);
        fixture.componentRef.setInput('collider', {...sphere, interaction: {sensor: false, layers: 1, mask: 0}});
        await fixture.whenStable();
        expect(fixture.nativeElement.textContent).toContain('Collision and overlap detection are disabled');
        fixture.componentRef.setInput('editable', false);
        await fixture.whenStable();
        expect(buttons().every(button => button.disabled)).toBe(true);
        buttons()[2].click();
        expect(changes).toHaveLength(1);
    });
});

describe('named collider layers', () => {
    it('assigns an unsigned named bit and previews Sensor conversion without changing the mask', async () => {
        const project = {
            physics_layers: {
                layers: [
                    {id: 'world', label: 'World', bit: 0},
                    {id: 'trigger', label: 'Trigger', bit: 31},
                    {id: 'retired', label: 'Retired', bit: 5, archived: true},
                ],
            },
        };
        TestBed.configureTestingModule({
            providers: [{provide: EditorService, useValue: {snapshot: () => ({project})}}],
        });
        const fixture = TestBed.createComponent(ColliderInspector);
        const collider: Collider = {
            kind: 'sphere', radius: 0.5, offset: [0, 0, 0],
            interaction: {layers: 1, sensor: false, mask: 7},
        };
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('collider', collider);
        await fixture.whenStable();
        const root = fixture.nativeElement as HTMLElement;
        const select = root.querySelector<HTMLSelectElement>('[aria-label="Collision layer"]')!;
        const buttons = () => [...root.querySelectorAll('button')];
        const emitted: Collider[] = [];
        fixture.componentInstance.interactionChanged.subscribe(change =>
            emitted.push(changeColliderInteraction(collider, change)));
        expect([...select.options].map(option => option.textContent?.trim())).toEqual([
            'Custom membership', 'World', 'Trigger',
        ]);
        expect(root.querySelector('[aria-label="Belongs to layer 6"]')?.parentElement?.textContent).toContain('Retired');

        select.value = '31';
        select.dispatchEvent(new Event('change'));
        expect(select.value).toBe('0');
        expect(emitted).toEqual([{...collider, interaction: {layers: 2 ** 31, sensor: false, mask: 7}}]);

        buttons().find(button => button.textContent?.trim() === 'Preview Trigger preset')!.click();
        await fixture.whenStable();
        expect(root.textContent).toContain('make this collider a Sensor');
        expect(emitted).toHaveLength(1);
        buttons().find(button => button.textContent?.trim() === 'Apply Trigger preset')!.click();
        expect(emitted[1]).toEqual({...collider, interaction: {layers: 2 ** 31, sensor: true, mask: 7}});
    });
});

describe('mesh collider baking', () => {
    it('publishes a static collider in one edit and preserves its layer filters', async () => {
        const mesh = {kind: 'static_tri_mesh', vertices: [[0, 0, 0], [1, 0, 0], [0, 1, 0]], indices: [0, 1, 2], offset: [0, 0, 0]} as const;
        const bakeMeshCollider = vi.fn(async () => mesh);
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {bakeMeshCollider}}]});
        const fixture = TestBed.createComponent(ColliderInspector);
        fixture.componentRef.setInput('collider', {
            kind: 'sphere', radius: 1, offset: [0, 0, 0], interaction: {sensor: true, layers: 4, mask: 8},
        });
        fixture.componentRef.setInput('editable', true);
        fixture.componentRef.setInput('bakeMeshKey', 'arch');
        const commits = vi.fn();
        const changes = vi.fn();
        fixture.componentInstance.editCommitted.subscribe(commits);
        fixture.componentInstance.colliderChanged.subscribe(changes);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        [...root.querySelectorAll('button')].find(control => control.textContent === 'Bake Static Triangle Mesh')!.click();
        await fixture.whenStable();
        expect(bakeMeshCollider).toHaveBeenCalledWith('arch', 'static_tri_mesh');
        expect(changes).toHaveBeenCalledWith({...mesh, interaction: {sensor: false, layers: 4, mask: 8}});
        expect(commits).toHaveBeenCalledTimes(1);
        expect(root.querySelector('[role=status]')?.textContent).toContain('Baked 1 collision triangles.');
    });
});
