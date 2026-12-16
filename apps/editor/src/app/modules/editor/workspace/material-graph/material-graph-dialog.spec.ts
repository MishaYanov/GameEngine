import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {invoke} from '@tauri-apps/api/core';
import {vi} from 'vitest';
import type {EditorCommand, EditorSnapshot, MaterialOverride, SceneEntity} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {emptyGraph} from '../../../../shared/components/graph/graph.models';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import type {InspectorSubject} from '../inspector-panel/inspector-subject';
import {SceneEditingService} from '../scene-editing.service';
import {MaterialGraphDialog} from './material-graph-dialog';

vi.mock('@tauri-apps/api/core', () => ({invoke: vi.fn()}));

describe('Material Graph dialog', () => {
    const prototype = HTMLDialogElement.prototype;
    const originalShow = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const originalClose = Object.getOwnPropertyDescriptor(prototype, 'close');

    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {
            configurable: true, value(this: HTMLDialogElement) { this.setAttribute('open', ''); },
        });
        Object.defineProperty(prototype, 'close', {
            configurable: true, value(this: HTMLDialogElement) { this.removeAttribute('open'); },
        });
    });

    beforeEach(() => vi.mocked(invoke).mockReset());

    afterAll(() => {
        if (originalShow) Object.defineProperty(prototype, 'showModal', originalShow);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (originalClose) Object.defineProperty(prototype, 'close', originalClose);
        else Reflect.deleteProperty(prototype, 'close');
    });

    async function setup(material: MaterialOverride = {base_color_factor: [0.25, 0.5, 0.75, 0.5]}) {
        const snapshot = signal<Pick<EditorSnapshot, 'mode' | 'revision' | 'scene_revision' | 'active_scene_id' | 'selection'>>({
            mode: 'edit', revision: 8, scene_revision: 3, active_scene_id: 'level', selection: ['cube'],
        });
        const entity: SceneEntity = {
            key: 'cube', name: 'Cube', model_path: 'cube.glb', renderable: true,
            material,
            transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
        };
        const subject: InspectorSubject = {
            address: {kind: 'scene', scene: 'level', object: 'cube'},
            scope: {workspaceGeneration: 2, nativeGeneration: 1, revision: 8},
            contentRevision: 3, access: 'scene-edit',
        };
        const error = signal<string | null>(null);
        const execute = vi.fn(async (_command: EditorCommand) => {
            snapshot.update(prior => ({...prior, revision: prior.revision + 1, scene_revision: prior.scene_revision + 1}));
            return snapshot();
        });
        const save = vi.fn(async () => snapshot());
        TestBed.configureTestingModule({providers: [
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => ({}), save: vi.fn()}},
            {provide: EditorService, useValue: {snapshot, workspaceGeneration: () => 2, execute, save, nativeAvailable: true}},
            {provide: SceneEditingService, useValue: {error, withCommittedEdit: async (action: () => Promise<void>) => {
                try { await action(); return true; }
                catch (failure) { error.set(String(failure)); return false; }
            }}},
        ]});
        const fixture = TestBed.createComponent(MaterialGraphDialog);
        fixture.componentRef.setInput('entity', entity);
        fixture.componentRef.setInput('subject', subject);
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const root = fixture.nativeElement as HTMLElement;
        const click = async (name: string) => {
            const button = [...root.querySelectorAll('button')].find(item => item.textContent?.trim() === name);
            expect(button, name).toBeDefined();
            button!.click();
            await fixture.whenStable();
        };
        await click(material.source_graph ? 'Edit Material Graph' : 'Create Material Graph');
        return {click, root, execute, save, snapshot};
    }

    it('limits the node palette and applies native output without changing opacity', async () => {
        const {click, execute, root} = await setup();
        expect([...root.querySelectorAll<HTMLSelectElement>('select[aria-label="Node type"] option')]
            .map(option => option.textContent?.trim())).toEqual(['Color', 'Multiply', 'Material output', 'Value']);
        vi.mocked(invoke).mockImplementation(async (_command, args) => ({
            source_graph: args && 'graph' in args ? args['graph'] : undefined,
            base_color_factor: [0.25, 0.5, 0.75, 1],
        }));
        await click('Apply to Mesh');

        expect(invoke).toHaveBeenCalledExactlyOnceWith('editor_compile_material_graph', {
            graph: expect.objectContaining({domain: 'shader'}),
        });
        expect(execute).toHaveBeenCalledExactlyOnceWith({
            type: 'set_material', key: 'cube', material: {
                source_graph: expect.objectContaining({domain: 'shader'}),
                base_color_factor: [0.25, 0.5, 0.75, 0.5],
            },
        }, 2, 8);
        expect(root.querySelector('dialog[open]')).toBeNull();
    });

    it.each([false, true])('preserves saturation, PBR and opacity when applying or detaching a graph (detach %s)', async detach => {
        const source = emptyGraph('shader');
        const pbr = {metallic: 0, weathering: {mask_asset_id: '11111111-1111-4111-8111-111111111111',
            base_color_linear: [0.2, 0.4, 0.6] as const, metallic: 1, roughness: 0.9, strength: 0.5}};
        const binding = {asset_id: '33333333-3333-4333-8333-333333333333',
            overrides: {saturation: {type: 'float', value: 0.5}}} as const;
        const {click, execute} = await setup({base_color_factor: [0.25, 0.5, 0.75, 0.5], saturation: 0, binding, source_graph: source, pbr});
        vi.mocked(invoke).mockResolvedValueOnce({source_graph: source, base_color_factor: [0.2, 0.4, 0.6, 1]});
        await click(detach ? 'Detach graph' : 'Apply to Mesh');

        if (detach) expect(invoke).not.toHaveBeenCalled();
        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'set_material', key: 'cube', material: detach
            ? {base_color_factor: [0.25, 0.5, 0.75, 0.5], saturation: 0, binding, pbr}
            : {base_color_factor: [0.2, 0.4, 0.6, 0.5], saturation: 0, binding, source_graph: source, pbr},
        }, 2, 8);
    });

    it('replaces the canvas with a focused discard decision and restores the edited graph', async () => {
        const {click, root, execute} = await setup();
        // The debounced preview may finish while the discard confirmation has focus.
        vi.mocked(invoke).mockResolvedValue({base_color_factor: [0.25, 0.5, 0.75, 1]});
        const workspace = root.querySelector<HTMLElement>('.graph-workspace')!;
        await click('Add node');
        const canvas = workspace.querySelector('editor-graph');
        expect(canvas?.querySelectorAll('editor-graph-node')).toHaveLength(3);

        await click('Close');

        expect(root.querySelector('dialog[open]')).not.toBeNull();
        expect(workspace.hidden).toBe(true);
        expect(root.querySelector('.discard-review [role=status]')?.textContent).toContain('Discard the changes');
        expect(root.ownerDocument.activeElement?.textContent?.trim()).toBe('Keep editing');

        await click('Keep editing');

        expect(root.querySelector('.discard-review')).toBeNull();
        expect(workspace.hidden).toBe(false);
        expect(root.ownerDocument.activeElement).toBe(workspace);
        expect(canvas?.querySelectorAll('editor-graph-node')).toHaveLength(3);

        await click('Close');
        await click('Discard changes');
        expect(root.querySelector('dialog[open]')).toBeNull();
        expect(execute).not.toHaveBeenCalled();
    });

    it('leaves the graph open for native diagnostics and rejects a stale apply', async () => {
        // A debounced preview and Apply can both request compilation for the same graph.
        vi.mocked(invoke).mockRejectedValue({code: 'missing_input', node: 'material', port: 'color', message: 'Connect a color.'});
        const {click, execute, root, snapshot} = await setup();
        await click('Apply to Mesh');
        expect(root.querySelector('[role=alert]')?.textContent).toContain('material · color · Connect a color.');
        expect(root.querySelector('dialog[open]')).not.toBeNull();
        vi.mocked(invoke).mockImplementation(async (_command, args) => ({
            source_graph: args && 'graph' in args ? args['graph'] : undefined,
            base_color_factor: [0.5, 0.5, 0.5, 1],
        }));
        snapshot.update(value => ({...value, revision: 9, scene_revision: 4}));
        await click('Apply to Mesh');
        expect(root.querySelector('[role=alert]')?.textContent).toContain('The scene changed.');
        expect(execute).not.toHaveBeenCalled();
    });

    it('previews compiled output without mutating the scene and saves the accepted revision', async () => {
        const {click, root, execute, save} = await setup();
        vi.mocked(invoke).mockImplementation(async (_command, args) => ({
            source_graph: args && 'graph' in args ? args['graph'] : undefined,
            base_color_factor: [0, 0.5, 1, 1],
        }));
        await click('Add node');
        await vi.waitFor(() => expect(root.querySelector('.material-preview output')?.textContent).toContain('#00bcff'));
        expect(execute).not.toHaveBeenCalled();
        expect(save).not.toHaveBeenCalled();

        await click('Save Scene');
        expect(execute).toHaveBeenCalledOnce();
        expect(save).toHaveBeenCalledExactlyOnceWith(2, 9);
        expect(root.querySelector('dialog[open] [role=status]')?.textContent).toBe('Scene saved');
    });

    it('retries a disk save without applying the graph again', async () => {
        const {click, root, execute, save} = await setup();
        vi.mocked(invoke).mockImplementation(async (_command, args) => ({
            source_graph: args && 'graph' in args ? args['graph'] : undefined,
            base_color_factor: [0.25, 0.5, 0.75, 1],
        }));
        save.mockRejectedValueOnce(new Error('Scene changed on disk.'));
        await click('Save Scene');
        expect(root.querySelector('dialog[open] [role=alert]')?.textContent).toContain('changed on disk');

        await click('Save Scene');
        expect(execute).toHaveBeenCalledOnce();
        expect(save.mock.calls).toEqual([[2, 9], [2, 9]]);
        expect(root.querySelector('dialog[open] [role=status]')?.textContent).toBe('Scene saved');
    });
});
