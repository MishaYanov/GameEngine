import {ComponentFixture, TestBed} from '@angular/core/testing';
import {signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorThemeService} from '../../../../core/editor/settings/editor-theme.service';
import {By} from '@angular/platform-browser';
import axe from 'axe-core';
import {vi} from 'vitest';
import type {SceneEntity, SceneOrganization} from '../../../../core/editor/editor.models';
import {SceneEntitiesPanel} from './scene-entities-panel';
import {SceneIsolation} from './scene-isolation-status';
import {EditorContextMenuTrigger} from '../../../../shared/components/context-menu/context-menu-trigger';
import type {ContextMenuItem} from '../../../../shared/builder/context-menu-builder';

function entity(key: string, parent: string | null = null, name = key): SceneEntity {
    return {key, parent, name, model_path: 'props/robot.glb', renderable: true,
        transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]}};
}
const nested = [entity('child', 'parent'), entity('parent'), entity('grandchild', 'child'), entity('other')];
const floors = [entity('floor1', null, 'Floor 1'), entity('floor2', null, 'Floor 2')];
const floorFolders: SceneOrganization = {
    folders: [{id: 'floor', name: 'Floor', parent: null}],
    root_membership: {},
};

describe('Hierarchy Scene view tools', () => {
    const execute = vi.fn();
    const action = vi.fn();
    const state = signal({workspace_generation: 7, settings: {view: 'scene'}, isolated_roots: [] as string[], hidden_meshes: [] as string[], pick_locked_meshes: [] as string[]});
    let fixture: ComponentFixture<SceneEntitiesPanel>;
    let root: HTMLElement;

    beforeEach(async () => {
        execute.mockReset();
        action.mockReset();
        state.set({...state(), isolated_roots: [], hidden_meshes: [], pick_locked_meshes: []});
        const entities = [{...entity('parent'), renderable: false}, entity('child', 'parent'), entity('other')];
        const editor = {
            execute, workspaceGeneration: () => 2, capabilities: () => null,
            snapshot: () => ({mode: 'edit', revision: 11, active_scene_id: 'scene-a', selection: ['child'], document: {entities}}),
        };
        await TestBed.configureTestingModule({
            imports: [SceneEntitiesPanel],
            providers: [SceneIsolation, {provide: EditorService, useValue: editor}, {provide: ViewportEditorService, useValue: {state, action}}],
        }).compileComponents();
        fixture = TestBed.createComponent(SceneEntitiesPanel);
        fixture.componentRef.setInput('scene', {projectOpen: true, entities});
        fixture.componentRef.setInput('selectedKeys', ['child']);
        root = fixture.nativeElement;
        await fixture.whenStable();
    });

    it('renames the focused object once on Enter and cancels with Escape', async () => {
        for (const key of ['Escape', 'Enter']) {
            root.querySelector('[role=tree]')!.dispatchEvent(new KeyboardEvent('keydown', {key: 'F2'}));
            await fixture.whenStable();
            const input = root.querySelector<HTMLInputElement>('.inline-name')!;
            expect(input.value).toBe('child');
            input.value = 'Renamed';
            input.dispatchEvent(new KeyboardEvent('keydown', {key, bubbles: true}));
            await fixture.whenStable();
            expect(root.querySelector('.inline-name')).toBeNull();
            if (key === 'Escape') expect(execute).not.toHaveBeenCalled();
        }
        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'rename', key: 'child', name: 'Renamed'}, 2, 11);
    });

    it('isolates through the native view, keeps descendants visible and restores without a document edit', async () => {
        root.querySelector<HTMLButtonElement>('[aria-label="Isolate selection"]')!.click();
        await fixture.whenStable();
        expect(action).toHaveBeenCalledWith({type: 'set_selection_isolation', enabled: true,
            expected_generation: 7, expected_revision: 11, scene_id: 'scene-a'});
        state.set({...state(), isolated_roots: ['parent']});
        await fixture.whenStable();
        expect([...root.querySelectorAll('.outside-isolation')].map(row => row.getAttribute('data-key'))).toEqual(['other']);
        root.querySelector<HTMLButtonElement>('[aria-label="Restore Scene visibility"]')!.click();
        await fixture.whenStable();
        expect(action).toHaveBeenLastCalledWith(expect.objectContaining({type: 'set_selection_isolation', enabled: false}));
        expect(execute).not.toHaveBeenCalled();
    });

    it('uses editor-only restrictions and shows matching branches with their ancestors', async () => {
        expect(root.querySelector('[data-key=parent] .mesh-actions')).toBeNull();
        root.querySelector<HTMLElement>('[data-key=child] [title="Hide mesh in Scene view"]')!.click();
        await fixture.whenStable();
        expect(action).toHaveBeenCalledWith({type: 'set_mesh_restriction', key: 'child', picking: false,
            restricted: true, expected_generation: 7, scene_id: 'scene-a'});
        state.set({...state(), hidden_meshes: ['child']});
        await fixture.whenStable();
        const filter = root.querySelector('select.type-filter') as HTMLSelectElement;
        filter.value = 'hidden';
        filter.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect([...root.querySelectorAll('[data-key]')].map(node => node.getAttribute('data-key'))).toEqual(['parent', 'child']);
        root.querySelector<HTMLButtonElement>('button[aria-label="Lock picking in Scene view"]')!.click();
        await fixture.whenStable();
        expect(action).toHaveBeenLastCalledWith(expect.objectContaining({key: 'child', picking: true, restricted: true}));
        expect(execute).not.toHaveBeenCalled();
    });
});

describe('SceneEntitiesPanel hierarchy', () => {
    const dialogPrototype = HTMLDialogElement.prototype;
    const originalShow = Object.getOwnPropertyDescriptor(dialogPrototype, 'showModal');
    const originalClose = Object.getOwnPropertyDescriptor(dialogPrototype, 'close');

    beforeAll(() => {
        Object.defineProperty(dialogPrototype, 'showModal', {
            configurable: true,
            value(this: HTMLDialogElement) {
                this.setAttribute('open', '');
            },
        });
        Object.defineProperty(dialogPrototype, 'close', {
            configurable: true,
            value(this: HTMLDialogElement) {
                this.removeAttribute('open');
                this.dispatchEvent(new Event('close'));
            },
        });
    });

    afterAll(() => {
        if (originalShow) Object.defineProperty(dialogPrototype, 'showModal', originalShow);
        else Reflect.deleteProperty(dialogPrototype, 'showModal');
        if (originalClose) Object.defineProperty(dialogPrototype, 'close', originalClose);
        else Reflect.deleteProperty(dialogPrototype, 'close');
    });

    let fixture: ComponentFixture<SceneEntitiesPanel>;
    let component: SceneEntitiesPanel;
    let root: HTMLElement;
    const requested = vi.fn();
    const reparented = vi.fn();
    const organized = vi.fn();
    const selectedSet = vi.fn();

    beforeEach(async () => {
        localStorage.clear(); requested.mockReset(); reparented.mockReset();
        organized.mockReset(); selectedSet.mockReset();
        await TestBed.configureTestingModule({imports: [SceneEntitiesPanel]}).compileComponents();
        fixture = TestBed.createComponent(SceneEntitiesPanel);
        fixture.componentRef.setInput('scene', {projectOpen: false, entities: []});
        component = fixture.componentInstance; root = fixture.nativeElement;
        component.selectionRequested.subscribe(requested);
        component.reparentRequested.subscribe(reparented);
        component.folderRequested.subscribe(organized);
        component.selectionSetRequested.subscribe(selectedSet);
        await fixture.whenStable();
    });
    async function open(entities: readonly SceneEntity[] = nested, selectedKeys: readonly string[] = []): Promise<void> {
        fixture.componentRef.setInput('scene', {projectOpen: true, entities});
        fixture.componentRef.setInput('selectedKeys', selectedKeys);
        await fixture.whenStable();
    }
    async function openFolders(
        organization = floorFolders,
        selectedKeys: readonly string[] = [],
        entities: readonly SceneEntity[] = floors,
    ): Promise<void> {
        fixture.componentRef.setInput('foldersEnabled', true);
        fixture.componentRef.setInput('scene', {projectOpen: true, entities, organization});
        fixture.componentRef.setInput('selectedKeys', selectedKeys);
        await fixture.whenStable();
    }
    function row(key: string): HTMLButtonElement {
        const result = root.querySelector<HTMLButtonElement>(`[data-key="${key}"]`);
        expect(result, `Missing hierarchy row: ${key}`).toBeTruthy(); return result!;
    }
    function tree(): HTMLElement {return root.querySelector('[role="tree"]')!;}
    function keys(): string[] {return [...root.querySelectorAll<HTMLElement>('[role="treeitem"]')].map(row => row.dataset['key']!);}
    async function keydown(key: string, options: KeyboardEventInit = {}): Promise<void> {
        tree().dispatchEvent(new KeyboardEvent('keydown', {...options, key, bubbles: true, cancelable: true}));
        await fixture.whenStable();
    }
    function dragEvent(type: string, transfer: DataTransfer): DragEvent {
        const event = new Event(type, {bubbles: true, cancelable: true});
        Object.defineProperty(event, 'dataTransfer', {value: transfer}); return event as DragEvent;
    }
    function transfer(): DataTransfer {
        const values = new Map<string, string>();
        return {effectAllowed: 'none', dropEffect: 'none',
            setData: (type: string, value: string) => values.set(type, value),
            getData: (type: string) => values.get(type) ?? ''} as unknown as DataTransfer;
    }

    async function dragRow(source: HTMLElement): Promise<DataTransfer> {
        const data = transfer();
        source.dispatchEvent(dragEvent('dragstart', data));
        await fixture.whenStable();
        return data;
    }

    function drag(key: string): Promise<DataTransfer> {
        return dragRow(row(key));
    }
    function action(label: string): HTMLButtonElement {
        return [...root.querySelectorAll<HTMLButtonElement>(
            '.hierarchy-actions button, .hierarchy-header-actions button, .hierarchy-tools button')]
            .find(button => button.getAttribute('aria-label') === label || button.textContent?.trim() === label)!;
    }


    function parentDialog(): HTMLDialogElement {
        return root.querySelector('dialog[open]')!;
    }

    function parentInput(): HTMLInputElement {
        return parentDialog().querySelector('input[role="combobox"]')!;
    }

    function parentButton(label: string): HTMLButtonElement {
        return [...parentDialog().querySelectorAll('button')].find(button => button.textContent?.trim() === label)!;
    }

    async function searchParent(query: string): Promise<void> {
        const input = parentInput();
        input.value = query;
        input.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    }

    async function selectParent(query: string): Promise<void> {
        await searchParent(query);
        const input = parentInput();
        input.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));
        await fixture.whenStable();
    }

    function folder(id: string): HTMLButtonElement {
        const result = root.querySelector<HTMLButtonElement>(`[data-folder-id="${id}"]`);
        expect(result, `Missing folder row: ${id}`).toBeTruthy();
        return result!;
    }

    function submit(): void {
        root.querySelector('hierarchy-folder-editor form')?.dispatchEvent(new Event('submit', {bubbles: true, cancelable: true}));
    }

    function contextAction(element: HTMLElement, id: string): Extract<ContextMenuItem, { kind: 'action' }> {
        const trigger = fixture.debugElement.queryAll(By.directive(EditorContextMenuTrigger))
            .find(candidate => candidate.nativeElement === element)!.injector.get(EditorContextMenuTrigger);
        const source = trigger.editorContextMenu();
        const items = typeof source === 'function' ? source() : source;
        const pending = [...items];
        while (pending.length) {
            const item = pending.shift()!;
            if (item.kind === 'action' && item.id === id) return item;
            if (item.kind === 'submenu') pending.push(...item.children);
        }
        throw new Error(`Missing entity context action: ${id}`);
    }

    it('recalls ordered multi-selections, drops deleted entries and resets on a scene change', async () => {
        await open(nested, ['parent', 'child']);
        await open(nested, ['other']);
        action('Previous selection').click();
        expect(selectedSet).toHaveBeenLastCalledWith(['parent', 'child']);
        await open(nested, ['parent', 'child']);
        action('Next selection').click();
        expect(selectedSet).toHaveBeenLastCalledWith(['other']);
        await open(nested, ['other']);
        await open(nested.filter(item => item.key !== 'child'), ['other']);
        expect(action('Previous selection').disabled).toBe(true);
        await open(nested, ['parent']);
        expect(action('Previous selection').disabled).toBe(false);
        fixture.componentRef.setInput('contextKey', 'another scene');
        await fixture.whenStable();
        expect(action('Previous selection').disabled).toBe(true);
    });

    it('combines asset, component, material and missing collider constraints without selecting ancestor rows', async () => {
        await open([entity('parent'), {...entity('child', 'parent'), material: {base_color_factor: [1, 1, 1, 1]}}, entity('other')]);
        const search = root.querySelector<HTMLInputElement>('.hierarchy-search')!;
        search.value = 'asset:robot component:mesh material:override missing:collider';
        search.dispatchEvent(new Event('input'));
        action('Saved filters').click();
        await fixture.whenStable();
        expect(row('parent')).toBeTruthy();
        expect(row('child')).toBeTruthy();
        expect(root.querySelector('[data-key="other"]')).toBeNull();
        [...root.querySelectorAll('button')].find(item => item.textContent.includes('Select matching objects (1)'))!.click();
        expect(selectedSet).toHaveBeenCalledWith(['child']);
    });

    it('persists an ordered group and skips objects since removed from the scene', async () => {
        await open(nested, ['other', 'child', 'grandchild']);
        action('Saved filters').click();
        await fixture.whenStable();
        const name = root.querySelector<HTMLInputElement>('[aria-label="Group name"]')!;
        name.value = 'Upper rooms';
        name.dispatchEvent(new Event('input'));
        name.closest('form')!.dispatchEvent(new Event('submit', {cancelable: true}));
        await fixture.whenStable();
        fixture.destroy();
        fixture = TestBed.createComponent(SceneEntitiesPanel);
        root = fixture.nativeElement;
        fixture.componentInstance.selectionSetRequested.subscribe(selectedSet);
        await open(nested.filter(item => item.key !== 'grandchild'));
        action('Saved filters').click();
        await fixture.whenStable();
        await vi.waitFor(() => expect(root.textContent).toContain('1 missing'));
        root.querySelector<HTMLButtonElement>('editor-hierarchy-filters .name')!.click();
        expect(selectedSet).toHaveBeenCalledWith(['other', 'child']);
    });

    it('restores personal folder colors and named search/type filters when reopening the panel', async () => {
        await openFolders();
        contextAction(folder('floor'), 'folder.color.Amber').execute();
        action('Saved filters').click();
        await fixture.whenStable();
        expect(folder('floor').title).toContain('Amber');
        const search = root.querySelector<HTMLInputElement>('.hierarchy-search')!;
        search.value = 'Floor 2';
        search.dispatchEvent(new Event('input'));
        const type = root.querySelector<HTMLSelectElement>('.type-filter')!;
        type.value = 'mesh';
        type.dispatchEvent(new Event('change'));
        const name = root.querySelector<HTMLInputElement>('[aria-label="Filter name"]')!;
        name.value = 'Upstairs';
        name.dispatchEvent(new Event('input'));
        await fixture.whenStable();
        root.querySelector('editor-hierarchy-filters form')!.dispatchEvent(new Event('submit', {cancelable: true}));
        await fixture.whenStable();
        fixture.destroy();
        fixture = TestBed.createComponent(SceneEntitiesPanel);
        root = fixture.nativeElement;
        await openFolders();
        await vi.waitFor(() => expect(folder('floor').title).toContain('Amber'));
        contextAction(folder('floor'), 'folder.color.Default').execute();
        action('Saved filters').click();
        await fixture.whenStable();
        expect(folder('floor').title).not.toContain('Amber');
        root.querySelector<HTMLButtonElement>('editor-hierarchy-filters .name')!.click();
        await fixture.whenStable();
        expect(root.querySelector<HTMLInputElement>('.hierarchy-search')!.value).toBe('Floor 2');
        expect(root.querySelector<HTMLSelectElement>('.type-filter')!.value).toBe('mesh');
        action('Saved filters').click();
        await fixture.whenStable();
        root.querySelector<HTMLButtonElement>('[aria-label="Remove filter Upstairs"]')!.click();
        await fixture.whenStable();
        expect(root.querySelector('editor-hierarchy-filters .name')).toBeNull();
        expect(organized).not.toHaveBeenCalled();
    });

    it('keeps a hidden selection visible as feedback and reveals it without selecting another object', async () => {
        await openFolders(floorFolders, ['floor1']);
        const search = root.querySelector<HTMLInputElement>('input[aria-label="Search Hierarchy"]')!;
        search.value = 'Floor 2';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(root.querySelector('[data-key="floor1"]')).toBeNull();
        expect(root.textContent).toContain('Floor 1 is outside this search.');
        [...root.querySelectorAll('button')].find(button => button.textContent.trim() === 'Reveal Selection')!.click();
        await fixture.whenStable();
        expect(row('floor1').getAttribute('aria-selected')).toBe('true');
        expect(search.value).toBe('');
        expect(requested).not.toHaveBeenCalled();
    });

    it('uses the same creation actions at scene root and scopes object creation to the selected folder', async () => {
        await openFolders();
        fixture.componentRef.setInput('creationActions', ['create_empty', 'create_directional_light']);
        fixture.componentRef.setInput('contextKey', 'first-scene');
        await fixture.whenStable();
        const created = vi.fn();
        component.creationRequested.subscribe(created);

        const emptyAtRoot = contextAction(action('Create Object'), 'hierarchy.create_empty');
        const lightAtRoot = contextAction(action('Create Object'), 'hierarchy.create_directional_light');
        const emptyInFolder = contextAction(folder('floor'), 'hierarchy.create_empty');
        expect(emptyAtRoot.label).toBe(emptyInFolder.label);
        const lightInFolder = contextAction(folder('floor'), 'hierarchy.create_directional_light');
        await lightAtRoot.execute();
        await emptyInFolder.execute();
        await lightInFolder.execute();
        expect(created.mock.calls).toEqual([
            [{action: 'create_directional_light', folder: null}],
            [{action: 'create_empty', folder: 'floor'}],
            [{action: 'create_directional_light', folder: 'floor'}],
        ]);

        fixture.componentRef.setInput('contextKey', 'replacement-scene');
        await fixture.whenStable();
        await emptyInFolder.execute();
        expect(created).toHaveBeenCalledTimes(3);
    });

    it('opens primitive creation from the keyboard and keeps the root creation scope', async () => {
        await openFolders();
        fixture.componentRef.setInput('creationActions', ['create_cube']);
        await fixture.whenStable();
        const trigger = action('Create Object');
        const created = vi.fn();
        component.creationRequested.subscribe(created);
        trigger.focus();
        trigger.dispatchEvent(new KeyboardEvent('keydown', {key: 'ContextMenu', bubbles: true, cancelable: true}));
        await fixture.whenStable();
        expect(trigger.getAttribute('aria-expanded')).toBe('true');
        await contextAction(trigger, 'hierarchy.create_cube').execute();
        expect(created).toHaveBeenCalledExactlyOnceWith({action: 'create_cube', folder: null});
    });

    it('builds entity actions for the clicked row independently of the current selection', async () => {
        await open(nested, ['parent']);
        const usages = vi.fn();
        const askAgent = vi.fn();
        component.usagesRequested.subscribe(usages);
        component.askAgentRequested.subscribe(askAgent);
        contextAction(row('child'), 'entity.ask-agent').execute();
        expect(askAgent).toHaveBeenCalledExactlyOnceWith('child');
        expect(requested).not.toHaveBeenCalled();
        contextAction(row('child'), 'entity.find-usages').execute();
        expect(usages).toHaveBeenCalledExactlyOnceWith('child');
        expect(requested).not.toHaveBeenCalled();
        contextAction(row('child'), 'entity.select').execute();
        expect(requested).toHaveBeenLastCalledWith('child');
        contextAction(row('child'), 'entity.move-to-root').execute();
        expect(reparented).toHaveBeenLastCalledWith({key: 'child', parent: null});

        contextAction(row('child'), 'entity.set-parent').execute();
        await fixture.whenStable();
        expect(parentDialog().textContent).toContain('Choose the new parent for child.');
        await selectParent('other');
        parentButton('Apply Parent').click();
        expect(reparented).toHaveBeenLastCalledWith({key: 'child', parent: 'other'});
        expect(row('parent').getAttribute('aria-selected')).toBe('true');
    });

    it('selects an authored parent or direct children from a row or keyboard context', async () => {
        await openFolders({...floorFolders, root_membership: {parent: 'floor'}}, ['other'],
            [...nested, entity('sibling', 'parent')]);
        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = 'grandchild';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(contextAction(row('parent'), 'entity.select-parent').disabled).toBe(true);
        expect(contextAction(row('grandchild'), 'entity.select-children').disabled).toBe(true);
        expect(root.querySelector('[data-key="sibling"]')).toBeNull();

        contextAction(row('parent'), 'entity.select-children').execute();
        fixture.componentRef.setInput('selectedKeys', ['child', 'sibling']);
        await fixture.whenStable();
        expect(selectedSet).toHaveBeenCalledExactlyOnceWith(['child', 'sibling']);
        expect(search.value).toBe('');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('child').id);
        expect(document.activeElement).toBe(tree());

        contextAction(tree(), 'entity.select-parent').execute();
        fixture.componentRef.setInput('selectedKeys', ['parent']);
        await fixture.whenStable();
        expect(selectedSet).toHaveBeenLastCalledWith(['parent']);
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('parent').id);
        expect(requested).not.toHaveBeenCalled();

        const stale = contextAction(tree(), 'entity.select-children');
        fixture.componentRef.setInput('contextKey', 'another-scene-with-the-same-keys');
        await fixture.whenStable();
        stale.execute();
        expect(selectedSet).toHaveBeenCalledTimes(2);
    });

    it('uses the active descendant for keyboard context actions and rechecks stale hierarchy contexts', async () => {
        await open(nested, ['parent']);
        await keydown('ArrowDown');
        requested.mockReset();
        contextAction(tree(), 'entity.select').execute();
        expect(requested).toHaveBeenCalledExactlyOnceWith('child');
        const move = contextAction(row('child'), 'entity.move-to-root');
        fixture.componentRef.setInput('contextKey', 'another-scene');
        await fixture.whenStable();
        move.execute();
        expect(reparented).not.toHaveBeenCalled();
    });

    it('reveals and focuses a usage source through collapsed ancestors', async () => {
        await open(nested, ['parent']);
        row('parent').querySelector<HTMLElement>('.disclosure')!.click();
        await fixture.whenStable();
        expect(keys()).not.toContain('grandchild');
        component.revealEntity('grandchild');
        await fixture.whenStable();
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('grandchild').id);
        expect(document.activeElement).toBe(tree());
        expect(requested).not.toHaveBeenCalled();
    });

    it('keeps the same feedback area and reveals the last object across creation messages', async () => {
        const entities = [...Array.from({length: 29}, (_, index) => entity(`item-${index}`)), entity('cube')];
        await open(entities, ['item-0']);
        const viewport = tree();
        const message = 'Created Cube. Edit it in the Inspector.';
        const feedback = root.querySelector('.selection-feedback')!;
        expect(feedback).not.toBeNull();
        // Even if the drawer is resized while Create is pending, reveal the full last row.
        Object.defineProperty(viewport, 'clientHeight', {
            get: () => feedback.querySelector('[role="status"]') ? 258 : 280,
        });

        fixture.componentRef.setInput('creationStatus', message);
        component.revealEntity('cube', {focus: false});
        await fixture.whenStable();
        expect(feedback.querySelector('[role="status"]')?.textContent?.trim()).toBe(message);
        expect(viewport.scrollTop + viewport.clientHeight).toBe(entities.length * 24);
        expect(document.activeElement).not.toBe(viewport);

        viewport.scrollTop = 56;
        viewport.dispatchEvent(new Event('scroll'));
        fixture.componentRef.setInput('creationStatus', null);
        await fixture.whenStable();
        expect(root.querySelector('.selection-feedback')).toBe(feedback);
        expect(viewport.scrollTop).toBe(56);
    });

    it('rechecks disabled and removed entities before executing an open context action', async () => {
        await open(nested, ['parent']);
        const select = contextAction(row('child'), 'entity.select');
        const move = contextAction(row('child'), 'entity.move-to-root');
        fixture.componentRef.setInput('disabled', true);
        await fixture.whenStable();
        select.execute();
        move.execute();
        expect(requested).not.toHaveBeenCalled();
        expect(reparented).not.toHaveBeenCalled();
        fixture.componentRef.setInput('disabled', false);
        await open([entity('parent')], ['parent']);
        select.execute();
        move.execute();
        expect(requested).not.toHaveBeenCalled();
        expect(reparented).not.toHaveBeenCalled();
    });

    it('keeps project-closed and empty-scene states readable', async () => {
        expect(root.textContent).toContain('Open a project to view its scene entities.');
        expect(root.querySelector('[role="tree"]')).toBeNull();
        await open([]);
        expect(root.textContent).toContain('Empty scene. Use Create Object to add something.');
        expect(root.querySelector('[role="treeitem"]')).toBeNull();
    });

    it('presents parent/child order and complete ARIA metadata even when source order is interleaved', async () => {
        await open();
        expect(keys()).toEqual(['parent', 'child', 'grandchild', 'other']);
        expect(row('parent').getAttribute('aria-level')).toBe('1');
        expect(row('child').getAttribute('aria-level')).toBe('2');
        expect(row('grandchild').getAttribute('aria-level')).toBe('3');
        expect(row('parent').getAttribute('aria-setsize')).toBe('2');
        expect(row('other').getAttribute('aria-posinset')).toBe('2');
        expect(row('parent').getAttribute('aria-expanded')).toBe('true');
        expect(row('grandchild').hasAttribute('aria-expanded')).toBe(false);
    });

    it('emits selection without optimistically replacing the authoritative selection', async () => {
        await open(nested, ['parent']);
        row('other').click();
        expect(requested).toHaveBeenCalledExactlyOnceWith('other');
        expect(row('parent').getAttribute('aria-selected')).toBe('true');
        expect(row('other').getAttribute('aria-selected')).toBe('false');
        fixture.componentRef.setInput('selectedKeys', ['other']); await fixture.whenStable();
        expect(row('other').getAttribute('aria-selected')).toBe('true');
        expect(row('parent').getAttribute('aria-selected')).toBe('false');
    });

    it('keeps the first selected entity active while displaying the entire received multi-selection', async () => {
        await open(nested, ['other', 'parent']);
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('other').id);
        expect(row('other').classList.contains('selected')).toBe(true);
        expect(row('parent').classList.contains('selected')).toBe(true);
        expect(root.querySelector('.entity-details')?.textContent).toContain('props/robot.glb');
    });

    it('collapses descendants without emitting selection and can reopen with the keyboard', async () => {
        await open();
        row('parent').querySelector<HTMLElement>('.disclosure')!.click(); await fixture.whenStable();
        expect(keys()).toEqual(['parent', 'other']);
        expect(row('parent').getAttribute('aria-expanded')).toBe('false');
        expect(requested).not.toHaveBeenCalled();
        await keydown('ArrowRight');
        expect(keys()).toEqual(['parent', 'child', 'grandchild', 'other']);
        expect(row('parent').getAttribute('aria-expanded')).toBe('true');
    });

    it('supports arrows, Home, End, Enter and parent navigation from the focused tree', async () => {
        await open(); tree().focus();
        await keydown('ArrowDown'); expect(requested).toHaveBeenLastCalledWith('child');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('child').id);
        await keydown('ArrowLeft'); expect(row('child').getAttribute('aria-expanded')).toBe('false');
        await keydown('ArrowLeft'); expect(requested).toHaveBeenLastCalledWith('parent');
        await keydown('End'); expect(requested).toHaveBeenLastCalledWith('other');
        await keydown('Home'); expect(requested).toHaveBeenLastCalledWith('parent');
        await keydown('Enter'); expect(requested).toHaveBeenLastCalledWith('parent');
    });

    it('reveals a descendant selected in the viewport through collapsed ancestors', async () => {
        await open();
        row('parent').querySelector<HTMLElement>('.disclosure')!.click(); await fixture.whenStable();
        expect(root.querySelector('[data-key="grandchild"]')).toBeNull();
        fixture.componentRef.setInput('selectedKeys', ['grandchild']); await fixture.whenStable();
        expect(row('parent').getAttribute('aria-expanded')).toBe('true');
        expect(row('child').getAttribute('aria-expanded')).toBe('true');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('grandchild').id);
    });

    it('supports name typeahead without forwarding tool shortcuts to the viewport', async () => {
        await open([entity('a', null, 'Arch'), entity('b', null, 'Bridge'), entity('c', null, 'Crate')]);
        await keydown('c'); expect(requested).toHaveBeenLastCalledWith('c');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('c').id);
    });

    it('bounds DOM rows for 12,000 entities and virtualizes scrolling and keyboard jumps', async () => {
        await open(Array.from({length: 12000}, (_, index) => entity(`item-${index}`)));
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
        const space = root.querySelector<HTMLElement>('.virtual-space')!;
        expect(space.style.height).toBe('288000px');
        TestBed.inject(EditorThemeService).setDensity('standard');
        await fixture.whenStable();
        expect(space.style.height).toBe('336000px');
        TestBed.inject(EditorThemeService).setDensity('comfortable');
        await fixture.whenStable();
        expect(space.style.height).toBe('384000px');
        tree().scrollTop = 6000 * 32; tree().dispatchEvent(new Event('scroll')); await fixture.whenStable();
        expect(row('item-6000')).toBeTruthy();
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('item-0').id);
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
        await keydown('End');
        expect(row('item-11999')).toBeTruthy();
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('item-11999').id);
        expect(requested).toHaveBeenLastCalledWith('item-11999');
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
    });

    it('traverses a deep hierarchy iteratively and keeps visible labels within a bounded indent', async () => {
        await open(Array.from({length: 3000}, (_, index) => entity(`deep-${index}`, index ? `deep-${index - 1}` : null)));
        await keydown('End');
        expect(row('deep-2999').getAttribute('aria-level')).toBe('3000');
        expect(Number.parseFloat(row('deep-2999').style.paddingInlineStart)).toBeLessThanOrEqual(102);
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
    });

    it('requests one reparent on an internal drop without rewriting the local scene', async () => {
        await open(); const data = await drag('other');
        const hover = dragEvent('dragover', data); row('parent').dispatchEvent(hover);
        expect(hover.defaultPrevented).toBe(true);
        row('parent').dispatchEvent(dragEvent('drop', data)); await fixture.whenStable();
        expect(reparented).toHaveBeenCalledExactlyOnceWith({key: 'other', parent: 'parent'});
        expect(row('other').getAttribute('aria-level')).toBe('1');
    });

    it('clears a parent when dropping onto the Scene root', async () => {
        await open(); const data = await drag('child');
        root.querySelector('.scene-root')!.dispatchEvent(dragEvent('drop', data)); await fixture.whenStable();
        expect(reparented).toHaveBeenCalledExactlyOnceWith({key: 'child', parent: null});
    });

    it('rejects self-parenting and parenting beneath descendants before emitting a command', async () => {
        await open(); let data = await drag('parent');
        row('parent').dispatchEvent(dragEvent('drop', data)); await fixture.whenStable();
        expect(reparented).not.toHaveBeenCalled();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('itself or its descendants');
        data = await drag('parent');
        const hover = dragEvent('dragover', data); row('grandchild').dispatchEvent(hover);
        expect(hover.defaultPrevented).toBe(false);
        row('grandchild').dispatchEvent(dragEvent('drop', data)); await fixture.whenStable();
        expect(reparented).not.toHaveBeenCalled();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('itself or its descendants');
    });

    it('ignores external or stale drag payloads', async () => {
        await open();
        const data = transfer();
        data.setData('application/x-game-engine-hierarchy-item', 'entity:other');
        row('parent').dispatchEvent(dragEvent('drop', data));
        expect(reparented).not.toHaveBeenCalled();
        const internal = await drag('other');
        fixture.componentRef.setInput('contextKey', 'different-project'); await fixture.whenStable();
        row('parent').dispatchEvent(dragEvent('drop', internal));
        expect(reparented).not.toHaveBeenCalled();
    });


    it('searches outside the virtual and filtered tree and applies the chosen parent explicitly', async () => {
        const distant = entity('distant', null, 'Knight Anchor');
        const source = entity('source', null, 'Edited Cube');
        const others = Array.from({length: 75}, (_, index) => entity(`object-${index}`));
        await openFolders(floorFolders, ['source'], [...others, distant, source, entity('descendant', 'source', 'Cube Door')]);
        const hierarchySearch = root.querySelector<HTMLInputElement>('input[aria-label="Search Hierarchy"]')!;
        hierarchySearch.value = 'Edited Cube';
        hierarchySearch.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(root.querySelector('[data-key="distant"]')).toBeNull();

        const opener = action('Make Child Of…');
        opener.focus();
        opener.click();
        await fixture.whenStable();
        expect(parentDialog().textContent).toContain('Edited Cube');
        expect(parentInput().getAttribute('aria-describedby')).toBeTruthy();
        expect(parentDialog().querySelectorAll('[role="option"]')).toHaveLength(60);
        expect(parentDialog().textContent).toContain('Refine your search');

        await searchParent('Cube Door');
        expect(parentDialog().querySelectorAll('[role="option"]')).toHaveLength(0);
        expect(parentButton('Apply Parent').disabled).toBe(true);
        await selectParent('Knight Anchor');
        expect(reparented).not.toHaveBeenCalled();
        expect(parentDialog().textContent).toContain('Selected parent: Knight Anchor');

        parentButton('Apply Parent').click();
        await fixture.whenStable();
        expect(reparented).toHaveBeenCalledExactlyOnceWith({key: 'source', parent: 'distant'});
        expect(requested).not.toHaveBeenCalled();
        expect(root.querySelector('dialog[open]')).toBeNull();
    });

    it('abandons a chosen parent after switching scenes with reused object keys', async () => {
        await open(nested, ['child']);
        action('Make Child Of…').click();
        await fixture.whenStable();
        await selectParent('other');
        const apply = parentButton('Apply Parent');
        fixture.componentRef.setInput('contextKey', 'second-scene');
        await fixture.whenStable();

        expect(root.querySelector('dialog[open]')).toBeNull();
        apply.click();
        expect(reparented).not.toHaveBeenCalled();
    });

    it('filters the common current parent and rechecks the chosen destination when its ancestry changes', async () => {
        await open(nested, ['child']);
        action('Make Child Of…').click();
        await fixture.whenStable();
        await searchParent('parent');
        expect(parentDialog().querySelectorAll('[role="option"]')).toHaveLength(0);
        await selectParent('other');
        expect(parentButton('Apply Parent').disabled).toBe(false);

        await open(nested.map(item => item.key === 'other' ? {...item, parent: 'child'} : item), ['child']);
        expect(parentButton('Apply Parent').disabled).toBe(true);
        expect(parentDialog().textContent).toContain('The chosen destination changed');
        parentButton('Apply Parent').click();
        expect(reparented).not.toHaveBeenCalled();
        parentButton('Cancel').click();
        await fixture.whenStable();
        expect(root.querySelector('dialog[open]')).toBeNull();
    });

    it('provides keyboard parent selection and an explicit Move to Root alternative', async () => {
        await open(nested, ['child']);
        action('Make Child Of…').click(); await fixture.whenStable();
        parentButton('Pick in Hierarchy').click();
        await fixture.whenStable();
        await keydown('End'); await keydown('Enter');
        expect(reparented).toHaveBeenLastCalledWith({key: 'child', parent: 'other'});
        expect(requested).not.toHaveBeenCalled();
        action('Move to Root').click(); await fixture.whenStable();
        expect(reparented).toHaveBeenLastCalledWith({key: 'child', parent: null});
    });

    it('parents several selected objects in one action and offers a keep-local option', async () => {
        fixture.componentRef.setInput('batchParentingEnabled', true);
        await open([...floors, entity('parent')], ['floor1', 'floor2']);
        action('Make Child Of…').click();
        await fixture.whenStable();
        const keepWorld = parentDialog().querySelector<HTMLInputElement>('input[type="checkbox"]')!;
        expect(keepWorld.checked).toBe(true);
        keepWorld.click();
        await fixture.whenStable();
        fixture.componentRef.setInput('selectedKeys', ['floor1']);
        await fixture.whenStable();
        await selectParent('parent');
        parentButton('Apply Parent').click();
        await fixture.whenStable();
        expect(reparented).toHaveBeenCalledExactlyOnceWith({
            key: 'floor1', keys: ['floor1', 'floor2'], parent: 'parent', keepWorld: false,
        });
    });

    it('cancels keyboard parenting with Escape', async () => {
        await open(nested, ['child']); action('Make Child Of…').click(); await fixture.whenStable();
        parentButton('Pick in Hierarchy').click();
        await fixture.whenStable();
        await keydown('Escape'); await keydown('End'); await keydown('Enter');
        expect(reparented).not.toHaveBeenCalled();
        expect(requested).toHaveBeenLastCalledWith('other');
    });

    it('closes the parent picker when the scene becomes read-only', async () => {
        await open(nested, ['child']);
        action('Make Child Of…').click();
        await fixture.whenStable();
        await selectParent('other');
        fixture.componentRef.setInput('disabled', true);
        await fixture.whenStable();

        expect(root.querySelector('dialog[open]')).toBeNull();
        expect(reparented).not.toHaveBeenCalled();
    });

    it('frames an object on double-click even while its first click selection is pending', async () => {
        await open(nested, ['child']);
        const frame = vi.fn();
        component.frameRequested.subscribe(frame);
        fixture.componentRef.setInput('selectingForFrame', 'child');
        fixture.componentRef.setInput('disabled', true);
        await fixture.whenStable();
        expect(row('child').disabled).toBe(false);
        expect(row('other').disabled).toBe(true);
        row('child').querySelector('.disclosure')!.dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 2}));
        row('child').dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 2, ctrlKey: true}));
        expect(frame).not.toHaveBeenCalled();
        row('child').dispatchEvent(new MouseEvent('click', {bubbles: true, detail: 2}));
        expect(frame).toHaveBeenCalledExactlyOnceWith('child');
    });

    it('blocks selection and parent changes during disabled authoring states', async () => {
        await open(nested, ['child']); fixture.componentRef.setInput('disabled', true); await fixture.whenStable();
        expect(row('child').disabled).toBe(true);
        row('other').click(); await keydown('End');
        const data = transfer(); const event = dragEvent('dragstart', data); row('child').dispatchEvent(event);
        expect(event.defaultPrevented).toBe(true);
        expect(requested).not.toHaveBeenCalled(); expect(reparented).not.toHaveBeenCalled();
        expect(tree().getAttribute('aria-disabled')).toBe('true');
    });

    it('shows backend parenting failures near the hierarchy and passes accessibility structure checks', async () => {
        await open(nested, ['child']);
        fixture.componentRef.setInput('actionError', 'The parent transform cannot preserve this pose.'); await fixture.whenStable();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('cannot preserve this pose');
        const report = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(violation => violation.id)).toEqual([]);
    });

    it('moves two keyboard-selected scene roots using the destination picker and waits for accepted membership', async () => {
        await openFolders();
        await keydown('ArrowDown');
        fixture.componentRef.setInput('selectedKeys', ['floor1']);
        await fixture.whenStable();
        await keydown('ArrowDown', {shiftKey: true});
        expect(selectedSet).toHaveBeenLastCalledWith(['floor1', 'floor2']);
        fixture.componentRef.setInput('selectedKeys', ['floor1', 'floor2']);
        await fixture.whenStable();
        action('Move to Folder…').click();
        await fixture.whenStable();
        const picker = root.querySelector<HTMLSelectElement>('hierarchy-folder-editor select')!;
        expect(document.activeElement).toBe(picker);
        expect([...picker.options].map(option => option.text)).toEqual(['Floor']);
        submit();
        expect(organized).toHaveBeenCalledExactlyOnceWith({
            type: 'move_roots_to_folder', roots: ['floor1', 'floor2'], folder: 'floor',
        });
        expect(reparented).not.toHaveBeenCalled();
        expect(row('floor1').getAttribute('aria-level')).toBe('1');
        await openFolders({...floorFolders, root_membership: {floor1: 'floor', floor2: 'floor'}}, ['floor1', 'floor2']);
        expect(row('floor1').getAttribute('aria-level')).toBe('2');
        expect(row('floor2').getAttribute('aria-selected')).toBe('true');
    });

    it('shows only matching objects and their folder ancestors while searching a collapsed folder', async () => {
        await openFolders({...floorFolders, root_membership: {floor1: 'floor', floor2: 'floor'}});
        await keydown('ArrowLeft');
        expect(root.querySelector('[data-key="floor2"]')).toBeNull();
        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = 'FLOOR 2';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(folder('floor').getAttribute('aria-expanded')).toBe('true');
        expect(row('floor2').getAttribute('aria-level')).toBe('2');
        expect(root.querySelector('[data-key="floor1"]')).toBeNull();
        await keydown('ArrowDown');
        expect(requested).toHaveBeenLastCalledWith('floor2');
        search.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
        await fixture.whenStable();
        expect(folder('floor').getAttribute('aria-expanded')).toBe('false');
    });

    it('shows matching folder contents with ancestor context and keyboard access', async () => {
        await openFolders({
            folders: [
                {id: 'site', name: 'Worksite', parent: null},
                {id: 'floor', name: 'Floor', parent: 'site'},
                {id: 'upper', name: 'Upper Floor', parent: 'floor'},
                {id: 'walls', name: 'Walls', parent: 'site'},
            ],
            root_membership: {concrete: 'floor', marker: 'upper', drywall: 'walls'},
        }, [], [
            entity('concrete', null, 'Concrete'),
            entity('bevel', 'concrete', 'Bevel'),
            entity('marker', null, 'Marker'),
            entity('drywall', null, 'Drywall'),
            entity('lamp', null, 'Lamp'),
        ]);
        await keydown('ArrowLeft');
        expect(folder('site').getAttribute('aria-expanded')).toBe('false');

        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = ' FLOOR ';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(folder('site').getAttribute('aria-expanded')).toBe('true');
        expect(folder('floor').getAttribute('aria-level')).toBe('2');
        expect(folder('upper').getAttribute('aria-level')).toBe('3');
        expect(row('marker').getAttribute('aria-level')).toBe('4');
        expect(row('concrete').getAttribute('aria-level')).toBe('3');
        expect(row('bevel').getAttribute('aria-level')).toBe('4');
        expect(keys()).toEqual([undefined, undefined, undefined, 'marker', 'concrete', 'bevel']);

        for (let step = 0; step < 5; step++) await keydown('ArrowDown');
        expect(requested).toHaveBeenLastCalledWith('bevel');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('bevel').id);

        search.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
        await fixture.whenStable();
        expect(folder('site').getAttribute('aria-expanded')).toBe('false');
    });

    it('collapses all branches and expands one through its context menu without changing selection', async () => {
        await openFolders({...floorFolders, root_membership: {parent: 'floor'}}, ['grandchild'],
            [...nested, entity('other-child', 'other')]);

        action('Collapse All').click();
        await fixture.whenStable();
        expect(tree().getAttribute('aria-activedescendant')).toBe(folder('floor').id);
        expect(document.activeElement).toBe(tree());
        expect(folder('floor').getAttribute('aria-expanded')).toBe('false');
        expect(root.querySelector('[data-key="grandchild"]')).toBeNull();
        expect(row('other').getAttribute('aria-expanded')).toBe('false');

        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = 'floor';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(action('Collapse All').disabled).toBe(false);
        expect(contextAction(tree(), 'folder.expand-branch').disabled).toBe(true);
        expect(row('grandchild').getAttribute('aria-selected')).toBe('true');
        action('Collapse All').click();
        await fixture.whenStable();
        expect(search.value).toBe('');
        expect(folder('floor').getAttribute('aria-expanded')).toBe('false');
        expect(root.querySelector('[data-key="grandchild"]')).toBeNull();

        contextAction(tree(), 'folder.expand-branch').execute();
        await fixture.whenStable();
        expect(row('parent').getAttribute('aria-expanded')).toBe('true');
        expect(row('child').getAttribute('aria-expanded')).toBe('true');
        expect(row('grandchild').getAttribute('aria-selected')).toBe('true');
        expect(row('other').getAttribute('aria-expanded')).toBe('false');
        expect(requested).not.toHaveBeenCalled();
        expect(selectedSet).not.toHaveBeenCalled();
    });

    it('deletes the clicked object without redirecting the command to the current selection', async () => {
        await open(nested, ['parent', 'other']);
        const deleted = vi.fn();
        component.deleteRequested.subscribe(deleted);
        const item = contextAction(row('child'), 'entity.delete');

        expect(item.destructive).toBe(true);
        expect(item.disabled).toBe(false);
        item.execute();
        expect(deleted).toHaveBeenCalledExactlyOnceWith('child');
        expect(requested).not.toHaveBeenCalled();
        expect(selectedSet).not.toHaveBeenCalled();

        fixture.componentRef.setInput('contextKey', 'another scene');
        await fixture.whenStable();
        item.execute();
        expect(deleted).toHaveBeenCalledTimes(1);
    });

    it('offers Delete for a linked Prop root while preserving its pinned children', async () => {
        const prefab = {source: {source_id: 'arch', path: 'arch.prefab.json'}, bindings: {}};
        await open(nested.map(object => object.key === 'parent' ? {...object, linked_prefab: prefab} : object));
        const deleted = vi.fn();
        component.deleteRequested.subscribe(deleted);

        const inherited = contextAction(row('grandchild'), 'entity.delete');
        expect(inherited.disabled).toBe(true);
        inherited.execute();
        const linkedRoot = contextAction(row('parent'), 'entity.delete');
        expect(linkedRoot.disabled).toBe(false);
        linkedRoot.execute();
        expect(deleted).toHaveBeenCalledExactlyOnceWith('parent');
    });

    it('shows Collapse All above the tree and restores a collapsed tree from a search with no matches', async () => {
        await openFolders({...floorFolders, root_membership: {floor1: 'floor'}});
        const collapse = action('Collapse All');
        expect(collapse.closest('.hierarchy-tools')).toBeTruthy();
        expect(collapse.textContent?.trim()).toBe('Collapse All');
        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = 'missing object';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(tree()).toBeNull();

        collapse.click();
        await fixture.whenStable();
        expect(search.value).toBe('');
        expect(folder('floor').getAttribute('aria-expanded')).toBe('false');
        expect(tree().getAttribute('aria-activedescendant')).toBe(folder('floor').id);
        expect(document.activeElement).toBe(tree());
        expect(collapse.disabled).toBe(true);
    });

    it('moves roots dropped on a folder but preserves a transform child and a stale drag', async () => {
        // An omitted parent is the wire representation for a scene root.
        const rootObject = {...floors[0], parent: undefined};
        await openFolders(floorFolders, [], [rootObject, entity('child', 'floor1')]);
        const child = await drag('child');
        const rejected = dragEvent('dragover', child);
        folder('floor').dispatchEvent(rejected);
        expect(rejected.defaultPrevented).toBe(false);
        folder('floor').dispatchEvent(dragEvent('drop', child));
        expect(organized).not.toHaveBeenCalled();
        const accepted = await drag('floor1');
        const hover = dragEvent('dragover', accepted);
        folder('floor').dispatchEvent(hover);
        expect(hover.defaultPrevented).toBe(true);
        folder('floor').dispatchEvent(dragEvent('drop', accepted));
        expect(organized).toHaveBeenCalledExactlyOnceWith({type: 'move_roots_to_folder', roots: ['floor1'], folder: 'floor'});
        expect(reparented).not.toHaveBeenCalled();
        const stale = await drag('floor1');
        fixture.componentRef.setInput('contextKey', 'another-scene');
        await fixture.whenStable();
        folder('floor').dispatchEvent(dragEvent('drop', stale));
        expect(organized).toHaveBeenCalledTimes(1);
    });

    it('drags folders into another folder or to Scene root using folder moves', async () => {
        await openFolders({
            folders: [...floorFolders.folders, {id: 'decals', name: 'Decals', parent: null},
                {id: 'tiles', name: 'Tiles', parent: 'floor'}],
            root_membership: {},
        });
        expect(folder('decals').draggable).toBe(true);
        const decals = await dragRow(folder('decals'));
        const hover = dragEvent('dragover', decals);
        folder('floor').dispatchEvent(hover);
        await fixture.whenStable();
        expect(hover.defaultPrevented).toBe(true);
        expect(folder('floor').classList.contains('drop-target')).toBe(true);
        folder('floor').dispatchEvent(dragEvent('drop', decals));
        expect(organized).toHaveBeenLastCalledWith({type: 'move_folder', id: 'decals', parent: 'floor'});

        const tiles = await dragRow(folder('tiles'));
        root.querySelector('.scene-root')!.dispatchEvent(dragEvent('drop', tiles));
        expect(organized).toHaveBeenLastCalledWith({type: 'move_folder', id: 'tiles', parent: null});
        expect(organized).toHaveBeenCalledTimes(2);
        expect(reparented).not.toHaveBeenCalled();
    });

    it('rejects invalid folder drop targets and stale folder drags', async () => {
        await openFolders({
            folders: [...floorFolders.folders, {id: 'decals', name: 'Decals', parent: null},
                {id: 'tiles', name: 'Tiles', parent: 'floor'}],
            root_membership: {},
        });
        for (const target of [folder('floor'), folder('tiles'), row('floor1')]) {
            const data = await dragRow(folder('floor'));
            const hover = dragEvent('dragover', data);
            target.dispatchEvent(hover);
            expect(hover.defaultPrevented).toBe(false);
            target.dispatchEvent(dragEvent('drop', data));
        }
        const unchanged = await dragRow(folder('tiles'));
        folder('floor').dispatchEvent(dragEvent('drop', unchanged));

        const stale = await dragRow(folder('floor'));
        fixture.componentRef.setInput('contextKey', 'different-scene');
        await fixture.whenStable();
        folder('decals').dispatchEvent(dragEvent('drop', stale));
        expect(organized).not.toHaveBeenCalled();
        expect(reparented).not.toHaveBeenCalled();
    });

    it('creates and renames folders with a keyboard form and focuses the parent after removal', async () => {
        const nestedFolders: SceneOrganization = {
            folders: [...floorFolders.folders, {id: 'decals', name: 'Decals', parent: 'floor'}],
            root_membership: {},
        };
        await openFolders(nestedFolders);
        await keydown('ArrowDown');
        await keydown('F2');
        const rename = root.querySelector<HTMLInputElement>('hierarchy-folder-editor input')!;
        expect(document.activeElement).toBe(rename);
        expect(rename.value).toBe('Decals');
        rename.value = 'Floor decals';
        rename.dispatchEvent(new Event('input', {bubbles: true}));
        submit();
        await fixture.whenStable();
        expect(organized).toHaveBeenLastCalledWith({type: 'rename_folder', id: 'decals', name: 'Floor decals'});
        contextAction(folder('floor'), 'folder.create').execute();
        await fixture.whenStable();
        const name = root.querySelector<HTMLInputElement>('hierarchy-folder-editor input')!;
        name.value = 'Tiles';
        name.dispatchEvent(new Event('input', {bubbles: true}));
        submit();
        await fixture.whenStable();
        expect(organized).toHaveBeenLastCalledWith({type: 'create_folder', parent: 'floor', name: 'Tiles'});
        await keydown('Delete');
        expect(organized).toHaveBeenLastCalledWith({type: 'remove_folder', id: 'decals'});
        await openFolders();
        expect(tree().getAttribute('aria-activedescendant')).toBe(folder('floor').id);
    });

    it('keeps filtered projection and focus virtualized in a scene with 12,000 folder members', async () => {
        const entities = Array.from({length: 12000}, (_, index) => entity(`item-${index}`));
        await openFolders({...floorFolders,
            root_membership: Object.fromEntries(entities.map(item => [item.key, 'floor']))}, [], entities);
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
        await keydown('End');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('item-11999').id);
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
        action('Collapse All').click();
        await fixture.whenStable();
        expect(root.querySelectorAll('[role="treeitem"]').length).toBe(1);
        contextAction(tree(), 'folder.expand-branch').execute();
        await fixture.whenStable();
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
        const search = root.querySelector<HTMLInputElement>('input[type="search"]')!;
        search.value = 'item-6000';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(root.querySelectorAll('[role="treeitem"]').length).toBe(2);
        expect(row('item-6000').getAttribute('aria-level')).toBe('2');
        search.value = 'floor';
        search.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        await keydown('End');
        expect(tree().getAttribute('aria-activedescendant')).toBe(row('item-11999').id);
        expect(root.querySelectorAll('[role="treeitem"]').length).toBeLessThan(40);
    });

    it('validates the folder interface with accessibility structure checks and cancels a name draft', async () => {
        await openFolders(floorFolders, ['floor1']);
        action('New Folder…').click();
        await fixture.whenStable();
        expect(root.querySelector('hierarchy-folder-editor button[type="submit"]')).toHaveProperty('disabled', true);
        const report = await axe.run(root, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(violation => violation.id)).toEqual([]);
        const field = root.querySelector('hierarchy-folder-editor input')!;
        field.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true, cancelable: true}));
        await fixture.whenStable();
        expect(root.querySelector('hierarchy-folder-editor')).toBeNull();
        expect(document.activeElement).toBe(tree());
        expect(organized).not.toHaveBeenCalled();
    });
});
