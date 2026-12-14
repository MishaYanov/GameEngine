import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import type {PrefabVariantOverride, PropDraftEdit} from '../../../../core/editor/linked-prefabs.models';
import type {PropWorkspaceObject} from './prop-workspace.service';
import {PropVariantObject} from './prop-variant-object';

const door: PropWorkspaceObject = {
    key: 'door', name: 'Inherited Door', parent: 'frame', components: [], level: 1,
    transform: {position: [1, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
};
const labelOverride: PrefabVariantOverride = {
    target: {source_entity: door.key, property: {kind: 'name'}}, value: {kind: 'name', value: 'Heavy Door'},
};

async function setup(overrides: readonly PrefabVariantOverride[] = []) {
    const fixture = TestBed.createComponent(PropVariantObject);
    fixture.componentRef.setInput('object', door);
    fixture.componentRef.setInput('overrides', overrides);
    const edits: PropDraftEdit[] = [];
    fixture.componentInstance.edited.subscribe(edit => edits.push(edit));
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    const name = root.querySelector<HTMLInputElement>('label input')!;
    const editName = async (value: string) => {
        name.value = value;
        name.dispatchEvent(new Event('input', {bubbles: true}));
        name.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
    };
    return {fixture, root, name, editName, edits};
}

it('commits typed overrides for the inherited field without replacing its source document', async () => {
    const {fixture, root, edits, name, editName} = await setup();
    expect(name.value).toBe('Inherited Door');
    expect(root.textContent?.match(/Inherited/g)).toHaveLength(4);
    await editName(' ');
    expect(root.querySelector('[role="alert"]')?.textContent).toContain('visible object name');
    expect(edits).toEqual([]);
    await editName('Heavy Door');
    expect(edits).toEqual([{type: 'set_variant_override', ...labelOverride}]);

    const x = root.querySelectorAll('editor-vector3-field')[1].querySelector<HTMLInputElement>('input')!;
    x.dispatchEvent(new FocusEvent('focus'));
    x.value = '90';
    x.dispatchEvent(new Event('input', {bubbles: true}));
    x.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
    await fixture.whenStable();
    expect(edits[1]).toEqual({
        type: 'set_variant_override',
        target: {source_entity: door.key, property: {kind: 'transform_rotation'}},
        value: {kind: 'vector', value: [Math.PI / 2, 0, 0]},
    });
    expect((await axe.run(root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
});

it('shows and reverts overrides for the current inherited object only', async () => {
    const other: PrefabVariantOverride = {
        target: {source_entity: 'frame', property: {kind: 'transform_scale'}},
        value: {kind: 'vector', value: [2, 2, 2]},
    };
    const {fixture, root, edits} = await setup([labelOverride, other]);
    const reverts = [...root.querySelectorAll('button')].filter(button => button.textContent.trim().startsWith('Revert'));
    expect(reverts.map(button => button.textContent.trim())).toEqual(['Revert Name']);
    reverts[0].click();
    await fixture.whenStable();
    expect(edits).toEqual([{type: 'revert_variant_override', target: labelOverride.target}]);
    fixture.componentRef.setInput('overrides', [other]);
    await fixture.whenStable();
    expect(root.textContent).not.toContain('Revert Name');
});
