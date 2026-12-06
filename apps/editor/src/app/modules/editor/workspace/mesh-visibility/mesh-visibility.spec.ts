import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {vi} from 'vitest';
import type {EditorCommand, ModelAsset, ProjectData} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {MeshVisibilitySettings} from '../../../../core/editor/mesh-visibility.models';
import {MeshVisibility} from './mesh-visibility';

const base = {model: '10000000-0000-4000-8000-000000000001', mesh: '20000000-0000-4000-8000-000000000001'};
const simplified = {model: '10000000-0000-4000-8000-000000000002', mesh: '20000000-0000-4000-8000-000000000002'};
const silhouette = {model: simplified.model, mesh: '20000000-0000-4000-8000-000000000003'};
const chimney = {model: '10000000-0000-4000-8000-000000000003', mesh: '20000000-0000-4000-8000-000000000004'};
const scene = {id: 'room', asset_path: 'scenes/room.json'};
const initialProject: ProjectData = {
    schema_version: 3, name: 'Visibility test', scenes: [scene], startup_scene_id: scene.id,
    fixed_hz: 60, max_catchup_steps: 8, behaviors: [], behavior_definitions: [],
};
const models: readonly ModelAsset[] = [
    {asset_id: base.model, name: 'Watchtower', path: 'structures/tower.glb', meshes: [{index: 0, id: base.mesh, name: 'Tower'}]},
    {asset_id: simplified.model, name: 'Proxy', path: 'structures/tower-proxies.glb', meshes: [
        {index: 3, id: simplified.mesh, name: 'Detail'}, {index: 7, id: silhouette.mesh, name: 'Silhouette'},
    ]},
    {asset_id: chimney.model, name: 'Chimney', path: 'structures/chimney.glb', meshes: [{index: 0, id: chimney.mesh, name: 'Chimney'}]},
    {asset_id: null, name: 'Uncataloged', path: 'other.glb', meshes: [{index: 0, id: base.mesh, name: 'Mesh'}]},
];

async function setup(visibility?: MeshVisibilitySettings, catalog = models) {
    const project = signal<ProjectData>({...initialProject, visibility});
    const revision = signal(8);
    const generation = signal(12);
    const modelAssets = signal<readonly ModelAsset[] | null>(catalog);
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type !== 'set_project') throw new Error('Unexpected command');
        project.set(command.project);
        revision.update(value => value + 1);
    });
    const assets = vi.fn(async () => catalog);
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        modelAssets, assets, execute, workspaceGeneration: generation,
        snapshot: () => ({project: project(), revision: revision(), mode: 'edit'}),
    }}]});
    const fixture = TestBed.createComponent(MeshVisibility);
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const root: HTMLElement = fixture.nativeElement;
    root.querySelector('details')!.open = true;
    await fixture.whenStable();
    const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
    const picker = (label: string) => [...root.querySelectorAll('editor-search-picker')]
        .find(node => node.querySelector('label')?.textContent.trim() === label)!;
    const pick = async (label: string, value: string, excluded?: string) => {
        const control = picker(label);
        control.querySelector('input')!.click();
        await fixture.whenStable();
        const choices = [...control.querySelectorAll<HTMLElement>('[role="option"]')];
        if (excluded) expect(choices.some(choice => choice.textContent.includes(excluded))).toBe(false);
        choices.find(choice => choice.textContent.includes(value))!.click();
        await fixture.whenStable();
    };
    const height = async (index: number, value: string) => {
        const field = root.querySelectorAll<HTMLInputElement>('input[inputmode="decimal"]')[index];
        field.value = value;
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    const flag = () => root.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
    const click = async (label: string) => {
        button(label).click();
        await fixture.whenStable();
    };
    const lodImport = async (text: string) => {
        root.querySelector<HTMLDetailsElement>('.lod-import')!.open = true;
        const field = root.querySelector<HTMLTextAreaElement>('.lod-import textarea')!;
        field.value = text;
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
    };
    return {fixture, root, project, revision, generation, execute, assets, button, picker, pick, height, flag, click, lodImport};
}

it('commits ordered levels and occlusion with stable IDs and the current project revision', async () => {
    const ui = await setup();
    await ui.pick('Base mesh', 'Watchtower', 'Uncataloged');
    await ui.click('Add LOD Level');
    await ui.pick('LOD 1 mesh', 'Proxy / Detail', 'Watchtower');
    await ui.click('Add LOD Level');
    await ui.pick('LOD 2 mesh', 'Proxy / Detail');
    expect(ui.button('Apply Mesh Visibility').disabled).toBe(true);
    expect(ui.root.textContent).toContain('different cataloged mesh');
    await ui.pick('LOD 2 mesh', 'Proxy / Silhouette');
    await ui.height(1, '127.999999999');
    expect(ui.button('Apply Mesh Visibility').disabled).toBe(true);
    expect(ui.root.textContent).toContain('strictly decreasing');
    await ui.height(1, '64.5');
    ui.flag().click();
    ui.project.update(project => ({...project, name: 'Edited elsewhere'}));
    ui.revision.set(11);
    await ui.fixture.whenStable();
    await ui.click('Apply Mesh Visibility');
    expect(ui.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project', project: {
        ...initialProject, name: 'Edited elsewhere', visibility: {
            mesh_lods: [{base, variants: [{source: simplified, below_height_px: 128}, {source: silhouette, below_height_px: 64.5}]}],
            occluders: [base],
        },
    }}, 12, 11);
    expect(ui.root.textContent).toContain('Use Save All');
    expect(ui.button('Apply Mesh Visibility').disabled).toBe(true);
});

it('allows removing an unavailable mesh through the same project transaction', async () => {
    const ui = await setup({mesh_lods: [{base, variants: [{source: simplified, below_height_px: 128}]}], occluders: [base]}, []);
    await ui.pick('Base mesh', 'Unavailable mesh');
    await ui.click('Remove Last Level');
    expect(ui.button('Apply Mesh Visibility').disabled).toBe(true);
    ui.flag().click();
    await ui.fixture.whenStable();
    await ui.click('Apply Mesh Visibility');
    expect(ui.project().visibility).toEqual({mesh_lods: [], occluders: []});
});

it('clears workspace-local drafts and exposes labelled keyboard controls', async () => {
    const ui = await setup();
    const picker = ui.picker('Base mesh').querySelector('input')!;
    picker.focus();
    await ui.fixture.whenStable();
    picker.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true}));
    await ui.fixture.whenStable();
    await ui.click('Add LOD Level');
    expect(ui.root.querySelector('legend')?.textContent).toContain('Mesh detail');
    expect(ui.root.querySelector('input[inputmode="decimal"]')).not.toBeNull();
    expect((await axe.run(ui.root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
    ui.generation.set(13);
    await ui.fixture.whenStable();
    expect(ui.root.querySelector('input[inputmode="decimal"]')).toBeNull();
    expect(ui.execute).not.toHaveBeenCalled();
});

it('applies multiple chain changes in one project edit after review and preserves unrelated visibility', async () => {
    const original = {base, variants: [{source: simplified, below_height_px: 128}]};
    const unrelated = {base: chimney, variants: [{source: silhouette, below_height_px: 64}]};
    const occluders = [base, chimney];
    const visibility = {mesh_lods: [original, unrelated], occluders};
    const ui = await setup(visibility);
    const replacements = [
        {base, variants: [{source: simplified, below_height_px: 192}]},
        {base: simplified, variants: [{source: silhouette, below_height_px: 48}]},
    ];
    await ui.lodImport(JSON.stringify({mesh_lods: replacements}));
    expect(ui.root.textContent).toContain('2 LOD chains ready to apply');
    expect((await axe.run(ui.root, {rules: {'color-contrast': {enabled: false}}})).violations).toEqual([]);
    expect(ui.execute).not.toHaveBeenCalled();
    expect(ui.project().visibility).toEqual(visibility);
    ui.project.update(project => ({...project, name: 'Latest project'}));
    ui.revision.set(14);
    await ui.fixture.whenStable();
    await ui.click('Apply LOD Chains');
    expect(ui.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project', project: {
        ...initialProject, name: 'Latest project', visibility: {
            mesh_lods: [replacements[0], unrelated, replacements[1]], occluders,
        },
    }}, 12, 14);
    expect(ui.root.textContent).toContain('Applied 2 LOD chains');
    expect(ui.button('Apply LOD Chains').disabled).toBe(true);
});

it('rejects a whole LOD draft for duplicate bases, unavailable meshes, invalid thresholds, or excessive size', async () => {
    const ui = await setup();
    const valid = {base, variants: [{source: simplified, below_height_px: 128}]};
    const unavailable = {model: simplified.model, mesh: '20000000-0000-4000-8000-000000000009'};
    for (const [text, diagnostic] of [
        [JSON.stringify({mesh_lods: [valid, valid]}), 'base mesh can only appear once'],
        [JSON.stringify({mesh_lods: [valid, {base: unavailable, variants: valid.variants}]}), 'base mesh is unavailable'],
        [JSON.stringify({mesh_lods: [{...valid, variants: [...valid.variants, {source: silhouette, below_height_px: 127.999999999}]}]}), 'strictly decreasing'],
        [JSON.stringify({mesh_lods: Array(129).fill(valid)}), 'between 1 and 128'],
        [JSON.stringify({mesh_lods: [valid]}) + ' '.repeat(128 * 1024), 'fit within 128 KiB'],
    ]) {
        await ui.lodImport(text);
        expect(ui.root.querySelector('.lod-import [role="alert"]')?.textContent).toContain(diagnostic);
        expect(ui.button('Apply LOD Chains').disabled).toBe(true);
        await ui.click('Apply LOD Chains');
    }
    expect(ui.execute).not.toHaveBeenCalled();
    await ui.click('Discard LOD Import');
    expect(ui.root.querySelector('.lod-import [role="alert"]')).toBeNull();
    expect(ui.button('Discard LOD Import').disabled).toBe(true);
});

it('keeps a selected mesh draft intact and clears imported JSON when the workspace changes', async () => {
    const ui = await setup();
    await ui.pick('Base mesh', 'Watchtower / Tower');
    await ui.click('Add LOD Level');
    const entry = {base, variants: [{source: simplified, below_height_px: 128}]};
    await ui.lodImport(JSON.stringify({mesh_lods: [entry]}));
    expect(ui.button('Apply LOD Chains').disabled).toBe(true);
    expect(ui.root.textContent).toContain('discard the selected mesh draft');
    await ui.click('Discard Draft');
    expect(ui.button('Apply LOD Chains').disabled).toBe(false);
    ui.generation.set(13);
    await ui.fixture.whenStable();
    expect(ui.root.querySelector<HTMLTextAreaElement>('.lod-import textarea')?.value).toBe('');
    expect(ui.button('Apply LOD Chains').disabled).toBe(true);
    expect(ui.execute).not.toHaveBeenCalled();
});
