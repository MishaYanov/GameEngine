import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import type {PropDraftEdit} from '../../../../core/editor/linked-prefabs.models';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {PropPreviewService} from './prop-preview.service';
import {PropVariantStructure} from './prop-variant-structure';
import {type PropWorkspaceObject, PropWorkspaceService} from './prop-workspace.service';

function object(key: string, name: string, parent: string | null): PropWorkspaceObject {
    return {key, name, parent, components: [], level: parent ? 1 : 0,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}};
}

const root = object('frame', 'Frame', null);
const inherited = object('panel', 'Entry panel', root.key);

describe('PropVariantStructure', () => {
    const prototype = HTMLDialogElement.prototype;
    const show = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const close = Object.getOwnPropertyDescriptor(prototype, 'close');
    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {configurable: true, value(this: HTMLDialogElement) {
            this.setAttribute('open', '');
        }});
        Object.defineProperty(prototype, 'close', {configurable: true, value(this: HTMLDialogElement) {
            this.removeAttribute('open');
            this.dispatchEvent(new Event('close'));
        }});
    });
    afterAll(() => {
        if (show) Object.defineProperty(prototype, 'showModal', show);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (close) Object.defineProperty(prototype, 'close', close);
        else Reflect.deleteProperty(prototype, 'close');
    });

    async function setup(initial: PropWorkspaceObject) {
        const document = signal({objects: [root, inherited]});
        const editDraft = vi.fn(async (edit: PropDraftEdit) => {
            if (edit.type === 'variant_add_child') document.update(state => ({
                objects: [...state.objects, object('local-child', edit.name, edit.parent)],
            }));
            return true;
        });
        const select = vi.fn(async (_key: string) => undefined);
        TestBed.configureTestingModule({providers: [
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => null, save: async () => undefined}},
            {provide: PropWorkspaceService, useValue: {
                editDraft, document, draft: signal({draft_id: 'active-draft'}), canEditDraft: () => true,
                draftPending: () => false, error: () => null,
            }},
            {provide: PropPreviewService, useValue: {select}},
        ]});
        const fixture = TestBed.createComponent(PropVariantStructure);
        fixture.componentRef.setInput('object', initial);
        fixture.componentRef.setInput('removedChildren', []);
        await fixture.whenStable();
        const view: HTMLElement = fixture.nativeElement;
        const button = (label: string) => [...view.querySelectorAll('button')]
            .find(control => (control.getAttribute('aria-label') ?? control.textContent.trim()) === label);
        const click = async (label: string) => {
            button(label)!.click();
            await fixture.whenStable();
        };
        return {fixture, view, editDraft, select, button, click, document};
    }

    it('adds a named local child to the chosen parent and selects the returned identity', async () => {
        const {view, button, editDraft, select, click, fixture} = await setup(root);
        expect(button('Remove Child')).toBeUndefined();
        await click('Add Child…');
        expect(button('Add Child')!.disabled).toBe(true);
        const name = view.querySelector<HTMLInputElement>('input')!;
        name.value = ' Local bracket ';
        name.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        await click('Add Child');
        expect(editDraft).toHaveBeenCalledExactlyOnceWith({type: 'variant_add_child', parent: root.key, name: 'Local bracket'});
        expect(select).toHaveBeenCalledExactlyOnceWith('local-child');
        expect(view.querySelector('dialog[open]')).toBeNull();
    });

    it('removes a subtree, returns selection to its parent, and restores an inherited child by stable key', async () => {
        const {fixture, editDraft, select, button, click, document} = await setup(inherited);
        await click('Remove Child');
        expect(editDraft).toHaveBeenLastCalledWith({type: 'variant_remove_subtree', source_entity: inherited.key});
        expect(select).toHaveBeenLastCalledWith(root.key);

        fixture.componentRef.setInput('object', root);
        fixture.componentRef.setInput('removedChildren', [inherited, object('hidden', 'Hidden fastener', 'another-suppressed')]);
        document.set({objects: [root]});
        await fixture.whenStable();
        expect(button('Restore Child Hidden fastener')!.disabled).toBe(true);
        await click('Restore Child Entry panel');
        expect(editDraft).toHaveBeenLastCalledWith({type: 'variant_restore_subtree', source_entity: inherited.key});
        expect(select).toHaveBeenLastCalledWith(inherited.key);
    });
});
