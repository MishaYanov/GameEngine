import {computed, signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import axe from 'axe-core';
import {vi} from 'vitest';
import type {EditorCommand, EditorSnapshot, ModelAsset, ProjectData, RustScriptCheckResult} from '../../../../core/editor/editor.models';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {
    type GlbPackPreset, type GlbPackReview, type GlbReimportResultRow, type GlbReimportReview,
    type SavedGlbPackPreset, validSavedGlbPackPresets,
} from '../../../../core/editor/glb-pack-import.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {SceneEditingService} from '../scene-editing.service';
import {AssetAuthoring} from './asset-authoring';

const model: ModelAsset = {name: 'Actor', path: 'models/actor.glb', kind: 'model',
    asset_id: 'actor-id', fingerprint: 'original', source_path: 'C:/Models/actor.glb'};
const bell: ModelAsset = {name: 'Bell', path: 'audio/bell.wav', kind: 'audio_clip', asset_id: 'bell-id'};

const project: ProjectData = {
    schema_version: 1, name: 'Import fixture', scenes: [{id: 'main', asset_path: 'main.json'}], startup_scene_id: 'main',
    fixed_hz: 60, max_catchup_steps: 3, behaviors: [], behavior_definitions: [], gameplay_settings: {difficulty: 'easy'},
};
const ruins: SavedGlbPackPreset = {name: 'Ruins', destination_folder: 'maps/ruins', name_prefix: 'ruins_'};

describe('AssetAuthoring', () => {
    const prototype = HTMLDialogElement.prototype;
    const show = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const close = Object.getOwnPropertyDescriptor(prototype, 'close');
    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {configurable: true, value(this: HTMLDialogElement) { this.setAttribute('open', ''); }});
        Object.defineProperty(prototype, 'close', {configurable: true, value(this: HTMLDialogElement) {
            this.removeAttribute('open'); this.dispatchEvent(new Event('close'));
        }});
    });
    afterAll(() => {
        if (show) Object.defineProperty(prototype, 'showModal', show);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (close) Object.defineProperty(prototype, 'close', close);
        else Reflect.deleteProperty(prototype, 'close');
    });

    async function setup(presets?: readonly SavedGlbPackPreset[]) {
        const current = signal<Pick<EditorSnapshot, 'revision' | 'active_scene_id' | 'mode' | 'selection' | 'transaction' | 'project'>>({
            revision: 7, active_scene_id: 'main', mode: 'edit', selection: ['actor'], transaction: null,
            project: presets ? {...project, static_glb_import_presets: presets} : project,
        });
        const execute = vi.fn(async (command: EditorCommand, _generation: number, _revision: number) => {
            if (command.type === 'set_project') {
                current.update(snapshot => ({...snapshot, revision: snapshot.revision + 1, project: command.project}));
            }
            return current();
        });
        const generation = signal(1);
        const nativeGeneration = signal(17);
        const chooseExternalGlb = vi.fn(async (): Promise<string | null> => 'C:/Models/new.glb');
        const chooseExternalWav = vi.fn(async (): Promise<string | null> => 'C:/Audio/bell.wav');
        const chooseExternalGlbPack = vi.fn(async (_scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>) =>
            ['C:/Models/column.glb', 'C:/Models/arch.glb']);
        const reviewExternalGlbPack = vi.fn(async (preset: GlbPackPreset, _scope: WorkspaceAssetScope): Promise<GlbPackReview> => ({
            review_id: 'reviewed-pack',
            files: ['column.glb', 'arch.glb'].map(source_name => ({
                source_name, destination_path: [preset.destination_folder, preset.name_prefix + source_name].filter(Boolean).join('/'),
                bytes: 2520, mesh_count: 1, error: null,
            })),
        }));
        const importExternalGlbPack = vi.fn(async (_reviewId: string, _scope: WorkspaceAssetScope) =>
            ({operation_id: 'operation', assets: [model, {...model, name: 'Second model'}], snapshot: current()}));
        const reviewGlbReimports = vi.fn(async (_scope: WorkspaceAssetScope, _retryId?: string): Promise<GlbReimportReview> => ({
            review_id: 'reimport-token', files: ['column.glb', 'arch.glb', 'floor.glb'].map(source_name => ({
                source_name, destination_path: 'models/' + source_name, error: null,
            })),
        }));
        const applyGlbReimports = vi.fn(async (_reviewId: string, _scope: WorkspaceAssetScope) => ({
            snapshot: current(), results: [] as readonly GlbReimportResultRow[], retry_id: null as string | null,
        }));
        const chooseParticlePng = vi.fn(async (): Promise<string | null> => 'C:/Sprites/star.png');
        const assets = vi.fn(async () => [model]);
        const operation = () => ({operation_id: 'operation', asset: model, snapshot: current()});
        const importExternalGlb = vi.fn(async (_source: string, _path: string, _scope: WorkspaceAssetScope) => operation());
        const importExternalWav = vi.fn(async (_source: string, _path: string, _scope: WorkspaceAssetScope) => ({...operation(), asset: bell}));
        const importParticleSprite = vi.fn(async (_source: string, _path: string, _scope: WorkspaceAssetScope) => operation());
        const saveRustScript = vi.fn(async (_path: string, _source: string, _replacement: unknown, _scope: WorkspaceAssetScope) => operation());
        const openRustScript = vi.fn(async () => ({path: 'scripts/bell.rs', source: '// saved bell script', fingerprint: 'existing'}));
        const checkRustScript = vi.fn(async (_path: string, _source: string, _scope: WorkspaceAssetScope): Promise<RustScriptCheckResult> => ({
            elapsed_ms: 42, wasm_bytes: 952,
        }));
        const reimportAsset = vi.fn(async (_id: string, _fingerprint: string, _source: string, _scope: WorkspaceAssetScope) => operation());
        const moveAsset = vi.fn(async (_id: string, _path: string, _scope: WorkspaceAssetScope) => operation());
        const savePrefab = vi.fn(async (_path: string, _generation?: number, _revision?: number) => ({path: 'gameplay.json'}));
        const committed = vi.fn(async (action: () => Promise<void>) => { await action(); return true; });
        TestBed.configureTestingModule({providers: [
            {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: async () => null, save: async () => undefined}},
            {provide: EditorService, useValue: {
                nativeAvailable: true, snapshot: current, workspaceGeneration: generation, busy: () => false,
                execute, capabilities: () => ({commands: [{name: 'set_project'}]}),
                playing: computed(() => current().mode === 'play'),
                chooseExternalGlb, chooseExternalWav, importExternalGlb, importExternalWav, reimportAsset, moveAsset, savePrefab, assets,
                    chooseParticlePng, chooseExternalGlbPack, reviewExternalGlbPack, importExternalGlbPack,
                    reviewGlbReimports, applyGlbReimports,
                    importParticleSprite,
                    saveRustScript,
                    openRustScript,
                    checkRustScript,
            }},
            {provide: ViewportEditorService, useValue: {state: () => ({workspace_generation: nativeGeneration()})}},
            {provide: SceneEditingService, useValue: {ready: () => true, error: () => null, withCommittedEdit: committed}},
        ]});
        const fixture = TestBed.createComponent(AssetAuthoring);
        fixture.componentRef.setInput('selected', model);
        await fixture.whenStable();
        const root: HTMLElement = fixture.nativeElement;
        const button = (text: string) => [...root.querySelectorAll('button')].find(button => (button.getAttribute('aria-label') ?? button.textContent.trim()) === text)!;
        const path = async (value: string) => {
            const field = root.querySelector<HTMLInputElement>('input')!;
            field.value = value; field.dispatchEvent(new Event('input'));
            await fixture.whenStable();
        };
        const source = (value: string) => {
            const field = root.querySelector('textarea')!;
            field.value = value;
            field.dispatchEvent(new Event('input'));
        };
        const setPresetInput = async (label: string, value: string) => {
            const input = [...root.querySelectorAll('editor-glb-pack-import label')]
                .find(labelEl => labelEl.textContent.trim().startsWith(label))!.querySelector('input')!;
            input.value = value;
            input.dispatchEvent(new Event('input', {bubbles: true}));
            await fixture.whenStable();
        };
        const chooseSavedPreset = async (name: string) => {
            const select = root.querySelector<HTMLSelectElement>('editor-glb-pack-import select')!;
            select.value = name;
            select.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        const click = async (name: string) => {
            button(name).click();
            await fixture.whenStable();
        };
        return {
            fixture,
            root,
            button,
            setPresetInput,
            chooseSavedPreset,
            click,
            execute,
            path,
            source,
            current,
            generation,
            nativeGeneration,
            chooseExternalGlb,
            chooseExternalGlbPack,
            reviewExternalGlbPack,
            importExternalGlbPack,
            reviewGlbReimports,
            applyGlbReimports,
            chooseExternalWav,
            importExternalGlb,
            importExternalWav,
            reimportAsset,
            moveAsset,
            savePrefab,
            assets,
            committed,
            importParticleSprite,
            saveRustScript,
            checkRustScript,
        };
    }

    it('imports a PNG particle sprite through the catalog publication path', async () => {
        const panel = await setup();
        panel.button('Import Particle Sprite…').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector<HTMLInputElement>('input')?.value).toBe('star.png');
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.importParticleSprite).toHaveBeenCalledExactlyOnceWith('C:/Sprites/star.png', 'star.png', {
            workspaceGeneration: 1, nativeGeneration: 17, revision: 7,
        });
    });

    it('creates an attachable Rust source asset from the edited text', async () => {
        const panel = await setup();
        panel.button('New Rust Script…').click();
        await panel.fixture.whenStable();
        const editor = panel.root.querySelector('textarea')!;
        expect(editor.value).toContain('impl Script for Behavior');
        editor.value += '\n// project behavior';
        editor.dispatchEvent(new Event('input'));
        await panel.fixture.whenStable();
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.saveRustScript).toHaveBeenCalledExactlyOnceWith('behavior.rs', editor.value, null, {
            workspaceGeneration: 1, nativeGeneration: 17, revision: 7,
        });
        expect(panel.assets).toHaveBeenCalledWith(true);
    });

    it('checks the current unsaved Rust draft only on request and keeps the dialog open', async () => {
        const panel = await setup();
        panel.button('New Rust Script…').click();
        await panel.fixture.whenStable();
        const check = panel.button('Check Script');
        expect(check.closest('dialog[open]')).not.toBeNull();
        await panel.path('../bad.rs');
        expect(check.disabled).toBe(true);
        await panel.path('scripts/custom.rs');
        panel.source('// unsaved source');
        await panel.fixture.whenStable();
        expect(panel.checkRustScript).not.toHaveBeenCalled();

        check.click();
        await panel.fixture.whenStable();
        expect(panel.checkRustScript).toHaveBeenCalledExactlyOnceWith('scripts/custom.rs', '// unsaved source', {
            workspaceGeneration: 1, nativeGeneration: 17, revision: 7,
        });
        expect(panel.root.querySelector('dialog[open] [role="status"]')?.textContent).toBe(
            'Script checked in 42 ms. Compiled size 952 bytes.');
        expect(panel.saveRustScript).not.toHaveBeenCalled();
        expect(panel.committed).not.toHaveBeenCalled();
        expect(panel.assets).not.toHaveBeenCalled();
        panel.source('// edited after check');
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('dialog[open] [role="status"]')?.textContent).toBe('');
    });

    it('checks edits at the saved Rust path and reports bounded plain-text diagnostics', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('selectedScript', {name: 'Bell', path: 'scripts/bell.rs', kind: 'rust_script', asset_id: 'bell-script'});
        await panel.fixture.whenStable();
        panel.button('Edit Rust Script…').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('input')?.readOnly).toBe(true);
        const message = 'error: unexpected token <bell>\n  --> scripts/bell.rs:1:3\n';
        panel.checkRustScript.mockRejectedValueOnce(new Error(message + 'a'.repeat(30_000)));
        panel.source('// replaced in the dialog');
        panel.button('Check Script').click();
        await panel.fixture.whenStable();
        expect(panel.checkRustScript).toHaveBeenCalledExactlyOnceWith('scripts/bell.rs', '// replaced in the dialog', {
            workspaceGeneration: 1, nativeGeneration: 17, revision: 7,
        });
        const diagnostics = panel.root.querySelector('dialog[open] [role="alert"]')!;
        const diagnosticText = diagnostics.textContent ?? '';
        expect(diagnosticText.startsWith(message)).toBe(true);
        expect(diagnostics.querySelector('bell')).toBeNull();
        expect(diagnosticText).toContain('Additional diagnostics omitted.');
        expect(diagnosticText.length).toBeLessThan(25 * 1024);
        expect(panel.saveRustScript).not.toHaveBeenCalled();
        expect(panel.committed).not.toHaveBeenCalled();
        expect(panel.assets).not.toHaveBeenCalled();
        const report = await axe.run(panel.root, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(violation => violation.id)).toEqual([]);
    });

    it.each(['draft source', 'destination', 'native workspace', 'revision', 'dialog'] as const)(
        'discards compiler output after the %s changes', async (change) => {
            const panel = await setup();
            let finish!: () => void;
            panel.checkRustScript.mockImplementationOnce(() => new Promise((resolve, reject) => {
                finish = change === 'native workspace' ? () => reject(new Error('Late diagnostics'))
                    : () => resolve({elapsed_ms: 5, wasm_bytes: 123});
            }));
            panel.button('New Rust Script…').click();
            await panel.fixture.whenStable();
            panel.button('Check Script').click();
            panel.fixture.detectChanges();
            expect(panel.button('Check Script').disabled).toBe(true);
            expect(panel.root.querySelector('dialog[open] [role="status"]')?.textContent).toBe('Checking script…');
            switch (change) {
                case 'draft source': panel.source('// newer draft'); break;
                case 'destination': await panel.path('renamed.rs'); break;
                case 'native workspace': panel.nativeGeneration.set(18); break;
                case 'revision': panel.current.update(value => ({...value, revision: 8})); break;
                case 'dialog':
                    panel.button('Close').click();
                    await panel.fixture.whenStable();
                    panel.button('New Rust Script…').click();
                    break;
            }
            finish();
            await Promise.resolve();
            await panel.fixture.whenStable();
            expect(panel.root.querySelector('dialog[open] [role="status"]')?.textContent).toBe('');
            expect(panel.root.querySelector('dialog[open] [role="alert"]')).toBeNull();
        });

    it('imports a PCM WAV, surfaces invalid content and moves the imported clip by ID', async () => {
        const panel = await setup();
        panel.button('Import Audio Clip…').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector<HTMLInputElement>('input')?.value).toBe('bell.wav');
        await panel.path('audio/bell.mp3');
        expect(panel.button('Apply Asset Operation').disabled).toBe(true);
        await panel.path('audio/bell.wav');
        panel.importExternalWav.mockRejectedValueOnce(new Error('Expected 16-bit mono PCM at 16000 Hz.'));
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('dialog[open] [role="alert"]')?.textContent).toContain('Expected 16-bit mono PCM');
        expect(panel.assets).not.toHaveBeenCalled();
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.importExternalWav).toHaveBeenLastCalledWith('C:/Audio/bell.wav', 'audio/bell.wav', {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
        expect(panel.assets).toHaveBeenCalledExactlyOnceWith(true);

        panel.fixture.componentRef.setInput('selected', bell);
        await panel.fixture.whenStable();
        expect(panel.button('Reimport GLB…').disabled).toBe(true);
        panel.button('Move Asset…').click();
        await panel.fixture.whenStable();
        await panel.path('audio/cues/bell.wav');
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.moveAsset).toHaveBeenCalledExactlyOnceWith('bell-id', 'audio/cues/bell.wav', {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
    });

    it('returns focus to the Import button after the picker is cancelled', async () => {
        const panel = await setup();
        panel.chooseExternalWav.mockImplementationOnce(async () => {
            panel.button('Save Gameplay Prefab…').focus();
            return null;
        });
        const trigger = panel.button('Import');
        panel.button('Import Audio Clip…').click();
        await panel.fixture.whenStable();
        expect(document.activeElement).toBe(trigger);
        expect(panel.root.querySelector('dialog[open]')).toBeNull();
    });

    it('imports an external GLB after committing edits with a captured workspace and revision', async () => {
        const panel = await setup();
        panel.button('Import GLB…').click();
        await panel.fixture.whenStable();
        expect(panel.root.querySelector<HTMLInputElement>('input')?.value).toBe('new.glb');
        await panel.path('props/new.glb');
        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(value => ({...value, revision: 12}));
            await action(); return true;
        });
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.importExternalGlb).toHaveBeenCalledExactlyOnceWith('C:/Models/new.glb', 'props/new.glb', {workspaceGeneration: 1, nativeGeneration: 17, revision: 12});
        expect(panel.assets).toHaveBeenCalledExactlyOnceWith(true);
        expect(panel.root.textContent).toContain('External GLB imported.');
    });

    it('reviews the shared folder and prefix, then imports the entire pack with its reviewed revision', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('defaultFolder', 'props');
        await panel.fixture.whenStable();
        panel.button('Import Static GLB Pack…').click();
        await panel.fixture.whenStable();
        const pack = panel.root.querySelector('editor-glb-pack-import')!;
        const fields = pack.querySelectorAll<HTMLInputElement>('input');
        expect(fields[0].value).toBe('props');
        expect(pack.textContent).toContain('column.glb');
        expect(pack.textContent).not.toContain('C:/Models');
        expect(panel.button('Import Pack').disabled).toBe(true);
        fields[1].value = 'ruins_'; fields[1].dispatchEvent(new Event('input'));
        await panel.fixture.whenStable();
        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(value => ({...value, revision: 12}));
            await action(); return true;
        });
        panel.button('Review Pack').click();
        await panel.fixture.whenStable();

        const scope = {workspaceGeneration: 1, nativeGeneration: 17, revision: 12};
        expect(panel.chooseExternalGlbPack).toHaveBeenCalledExactlyOnceWith({workspaceGeneration: 1, nativeGeneration: 17});
        expect(panel.reviewExternalGlbPack).toHaveBeenCalledExactlyOnceWith(
            {destination_folder: 'props', name_prefix: 'ruins_'}, scope,
        );
        expect(pack.querySelectorAll('tbody tr')).toHaveLength(2);
        expect(pack.querySelector('table')!.textContent).toContain('props/ruins_arch.glb');
        expect(panel.importExternalGlbPack).not.toHaveBeenCalled();
        const accessibility = await axe.run(pack, {rules: {'color-contrast': {enabled: false}}});
        expect(accessibility.violations).toEqual([]);

        panel.button('Import Pack').click();
        await panel.fixture.whenStable();
        expect(panel.importExternalGlbPack).toHaveBeenCalledExactlyOnceWith('reviewed-pack', scope);
        expect(panel.assets).toHaveBeenCalledExactlyOnceWith(true);
        expect(pack.querySelector('dialog[open]')).toBeNull();
        expect(pack.textContent).toContain('Imported 2 GLB models.');
    });

    it('saves and reuses a named project preset with exact scope and a fresh pack review', async () => {
        const panel = await setup();
        await panel.click('Import Static GLB Pack…');
        await panel.setPresetInput('Destination folder', ruins.destination_folder);
        await panel.setPresetInput('Name prefix', ruins.name_prefix);
        await panel.setPresetInput('Preset name', ' Ruins ');
        await panel.click('Review Pack');
        expect(panel.button('Import Pack').disabled).toBe(false);

        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(snapshot => ({...snapshot, revision: 10, project: {...snapshot.project, game_hud: 'hud.json'}}));
            await action();
            return true;
        });
        await panel.click('Save Preset');
        expect(panel.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_project',
            project: {...project, game_hud: 'hud.json', static_glb_import_presets: [ruins]},
        }, 1, 10);
        expect(panel.root.querySelector<HTMLSelectElement>('editor-glb-pack-import select')?.value).toBe('Ruins');
        expect(panel.button('Import Pack').disabled).toBe(true);
        expect(panel.root.textContent).toContain('Use Save All to keep it.');

        await panel.chooseSavedPreset('');
        const prefix = panel.root.querySelector<HTMLInputElement>('editor-glb-pack-import input[placeholder="Optional"]')!;
        expect(prefix.value).toBe(ruins.name_prefix);
        // A native input can change before the next Angular render following preset reselection.
        prefix.value = 'temporary-';
        prefix.dispatchEvent(new Event('input', {bubbles: true}));
        await panel.chooseSavedPreset('Ruins');
        expect(prefix.value).toBe(ruins.name_prefix);
        expect(panel.button('Update Preset').disabled).toBe(true);

        await panel.click('Close');
        await panel.click('Import Static GLB Pack…');
        await panel.chooseSavedPreset('Ruins');
        await panel.click('Review Pack');
        expect(panel.reviewExternalGlbPack).toHaveBeenLastCalledWith({
            destination_folder: ruins.destination_folder, name_prefix: ruins.name_prefix,
        }, {workspaceGeneration: 1, nativeGeneration: 17, revision: 11});
    });

    it('updates and removes only the selected preset, preserving other project presets', async () => {
        const city: SavedGlbPackPreset = {name: 'City', destination_folder: '', name_prefix: 'city_'};
        const panel = await setup([ruins, city]);
        await panel.click('Import Static GLB Pack…');
        await panel.setPresetInput('Preset name', 'rUiNs');
        expect(panel.button('Save Preset').disabled).toBe(true);
        expect(panel.root.textContent).toContain('already uses that name');
        await panel.chooseSavedPreset('Ruins');
        await panel.setPresetInput('Preset name', 'Ancient Ruins');
        await panel.setPresetInput('Name prefix', 'new_');
        await panel.click('Update Preset');
        const updated = {...ruins, name: 'Ancient Ruins', name_prefix: 'new_'};
        expect(panel.current().project.static_glb_import_presets).toEqual([updated, city]);
        expect(panel.root.querySelector<HTMLSelectElement>('editor-glb-pack-import select')?.value).toBe('Ancient Ruins');

        await panel.click('Remove Preset');
        expect(panel.current().project.static_glb_import_presets).toEqual([city]);
        expect(panel.root.querySelector<HTMLSelectElement>('editor-glb-pack-import select')?.value).toBe('');
        await panel.click('Review Pack');
        expect(panel.reviewExternalGlbPack).toHaveBeenLastCalledWith({
            destination_folder: updated.destination_folder, name_prefix: updated.name_prefix,
        }, {workspaceGeneration: 1, nativeGeneration: 17, revision: 9});
    });

    it('blocks a stale preset from overwriting or reviewing an external project preset change', async () => {
        const panel = await setup([ruins]);
        await panel.click('Import Static GLB Pack…');
        await panel.chooseSavedPreset('Ruins');
        await panel.click('Review Pack');
        expect(panel.button('Import Pack').disabled).toBe(false);
        await panel.setPresetInput('Name prefix', 'local_');
        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(snapshot => ({...snapshot, revision: 12, project: {
                ...snapshot.project, static_glb_import_presets: [{...ruins, name_prefix: 'external_'}],
            }}));
            await action();
            return true;
        });
        await panel.click('Update Preset');
        expect(panel.execute).not.toHaveBeenCalled();
        expect(panel.button('Review Pack').disabled).toBe(true);
        expect(panel.button('Import Pack').disabled).toBe(true);
        expect(panel.button('Remove Preset').disabled).toBe(true);
        await panel.click('Reload Preset');
        await panel.click('Review Pack');
        expect(panel.reviewExternalGlbPack).toHaveBeenLastCalledWith({
            destination_folder: ruins.destination_folder, name_prefix: 'external_',
        }, {workspaceGeneration: 1, nativeGeneration: 17, revision: 12});
    });

    it('validates saved preset names, relative folder syntax and list bounds', () => {
        expect(validSavedGlbPackPresets([ruins])).toBe(true);
        expect(validSavedGlbPackPresets([ruins, {...ruins, name: 'rUiNs'}])).toBe(false);
        expect(validSavedGlbPackPresets([{...ruins, name: ' Ruins'}])).toBe(false);
        expect(validSavedGlbPackPresets([{...ruins, destination_folder: '/outside'}])).toBe(false);
        expect(validSavedGlbPackPresets([{...ruins, destination_folder: 'props/../outside'}])).toBe(false);
        expect(validSavedGlbPackPresets([{...ruins, name_prefix: 'a:b'}])).toBe(false);
        expect(validSavedGlbPackPresets(Array.from({length: 33}, (_, index) => ({...ruins, name: String(index)})))).toBe(false);
    });

    it('requires an eligible recorded source for every reimport file before applying', async () => {
        const panel = await setup();
        panel.reviewGlbReimports.mockResolvedValueOnce({review_id: null, files: [
            {source_name: 'column.glb', destination_path: 'models/column.glb', error: null},
            {source_name: 'arch.glb', destination_path: null, error: 'No imported GLB has this recorded source'},
        ]});
        await panel.click('Reimport GLB Pack…');
        const dialog = panel.root.querySelector('editor-glb-pack-import dialog[open]')!;
        expect(dialog.textContent).toContain('Reimport GLB Pack');
        expect(dialog.querySelector('input[placeholder="Assets root"]')).toBeNull();
        expect(panel.button('Reimport Pack').disabled).toBe(true);
        await panel.click('Review Reimports');
        expect(panel.reviewGlbReimports).toHaveBeenCalledExactlyOnceWith({workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
        expect(dialog.querySelector('tbody tr:last-child')?.textContent).toContain('No imported GLB has this recorded source');
        expect(panel.button('Reimport Pack').disabled).toBe(true);
        expect(panel.applyGlbReimports).not.toHaveBeenCalled();
        expect(panel.reviewExternalGlbPack).not.toHaveBeenCalled();
    });

    it('reapproves a corrected failed and skipped subset, retaining the earlier success', async () => {
        const panel = await setup();
        panel.chooseExternalGlbPack.mockResolvedValueOnce(['column.glb', 'arch.glb', 'floor.glb']);
        panel.applyGlbReimports.mockResolvedValueOnce({snapshot: panel.current(), retry_id: 'recovery-token', results: [
            {asset_id: 'column', path: 'models/column.glb', status: 'reimported', error: null},
            {asset_id: 'arch', path: 'models/arch.glb', status: 'failed', error: 'The source changed after review'},
            {asset_id: 'floor', path: 'models/floor.glb', status: 'skipped', error: null},
        ]});
        await panel.click('Reimport GLB Pack…');
        await panel.click('Review Reimports');
        await panel.click('Reimport Pack');
        expect(panel.applyGlbReimports).toHaveBeenCalledExactlyOnceWith('reimport-token',
            {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
        expect(panel.assets).toHaveBeenCalledExactlyOnceWith(true);
        expect(panel.importExternalGlbPack).not.toHaveBeenCalled();
        const dialog = panel.root.querySelector('editor-glb-pack-import dialog[open]')!;
        expect(dialog.querySelector('caption')?.textContent).toBe('GLB reimport results');
        const rows = [...dialog.querySelectorAll('tbody tr')].map(row => row.textContent);
        expect(rows[0]).toContain('Reimported');
        expect(rows[1]).toContain('Failed');
        expect(rows[1]).toContain('The source changed after review');
        expect(rows[2]).toContain('Skipped');
        expect(dialog.textContent).toContain('Reimported 1 of 3 GLB models.');
        expect(panel.button('Reimport Pack')).toBeUndefined();

        const remaining = [
            {source_name: 'arch.glb', destination_path: 'models/arch.glb', error: null},
            {source_name: 'floor.glb', destination_path: 'models/floor.glb', error: null},
        ];
        panel.reviewGlbReimports.mockResolvedValueOnce({review_id: null, files: [
            {...remaining[0], error: 'This is not a complete GLB'}, remaining[1],
        ]});
        panel.current.update(snapshot => ({...snapshot, revision: 8}));
        await panel.click('Review Failed and Skipped');
        expect(panel.reviewGlbReimports).toHaveBeenLastCalledWith({
            workspaceGeneration: 1, nativeGeneration: 17, revision: 8,
        }, 'recovery-token');
        expect(panel.button('Reimport Remaining Files').disabled).toBe(true);

        panel.reviewGlbReimports.mockResolvedValueOnce({review_id: 'new-approval', files: remaining});
        await panel.click('Review Failed and Skipped');
        expect(dialog.querySelectorAll('tbody tr')).toHaveLength(2);
        expect(dialog.querySelector('table')?.textContent).not.toContain('column.glb');
        panel.applyGlbReimports.mockResolvedValueOnce({snapshot: panel.current(), retry_id: null, results: [
            {asset_id: 'arch', path: 'models/arch.glb', status: 'reimported', error: null},
            {asset_id: 'floor', path: 'models/floor.glb', status: 'reimported', error: null},
        ]});
        await panel.click('Reimport Remaining Files');
        expect(panel.applyGlbReimports).toHaveBeenLastCalledWith('new-approval', {
            workspaceGeneration: 1, nativeGeneration: 17, revision: 8,
        });
        expect(dialog.querySelectorAll('tbody tr')).toHaveLength(3);
        expect(dialog.textContent).toContain('Reimported 3 of 3 GLB models.');
        expect(panel.button('Review Failed and Skipped')).toBeUndefined();
    });

    it('shows the failing file and blocks the entire pack after a rejected review', async () => {
        const panel = await setup();
        panel.reviewExternalGlbPack.mockResolvedValueOnce({review_id: null, files: [
            {source_name: 'column.glb', destination_path: 'column.glb', bytes: 2520, mesh_count: 1, error: null},
            {source_name: 'arch.glb', destination_path: 'arch.glb', bytes: null, mesh_count: null, error: 'Destination already exists.'},
        ]});
        panel.button('Import Static GLB Pack…').click();
        await panel.fixture.whenStable();
        const folder = panel.root.querySelector<HTMLInputElement>('editor-glb-pack-import input')!;
        folder.value = '../outside'; folder.dispatchEvent(new Event('input'));
        await panel.fixture.whenStable();
        expect(panel.button('Review Pack').disabled).toBe(true);
        folder.value = ''; folder.dispatchEvent(new Event('input'));
        await panel.fixture.whenStable();
        panel.button('Review Pack').click();
        await panel.fixture.whenStable();
        const table = panel.root.querySelector('editor-glb-pack-import table')!;
        expect(table.querySelector('tbody tr:last-child')?.textContent).toContain('Destination already exists.');
        expect(panel.button('Import Pack').disabled).toBe(true);
        expect(panel.importExternalGlbPack).not.toHaveBeenCalled();
    });

    it('invalidates a successful pack review when a shared setting or workspace revision changes', async () => {
        const panel = await setup();
        const click = async (label: string) => {
            panel.button(label).click();
            await panel.fixture.whenStable();
        };
        await click('Import Static GLB Pack…');
        await click('Review Pack');
        expect(panel.button('Import Pack').disabled).toBe(false);
        const prefix = panel.root.querySelectorAll<HTMLInputElement>('editor-glb-pack-import input')[1];
        prefix.value = 'another_'; prefix.dispatchEvent(new Event('input'));
        await panel.fixture.whenStable();
        expect(panel.button('Import Pack').disabled).toBe(true);

        await click('Review Pack');
        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(value => ({...value, revision: 9}));
            await action(); return true;
        });
        await click('Import Pack');
        expect(panel.importExternalGlbPack).not.toHaveBeenCalled();
        expect(panel.root.querySelector('editor-glb-pack-import [role="alert"]')?.textContent).toContain('Review the pack again.');
        expect(panel.button('Import Pack').disabled).toBe(true);
    });

    it('rejects unsafe destinations and preserves reimport errors for retry with the captured identity', async () => {
        const panel = await setup();
        panel.button('Import GLB…').click();
        await panel.fixture.whenStable();
        await panel.path('../outside.glb');
        expect(panel.button('Apply Asset Operation').disabled).toBe(true);
        panel.root.querySelector<HTMLDialogElement>('dialog')!.close();
        await panel.fixture.whenStable();
        panel.reimportAsset.mockRejectedValueOnce(new Error('The asset fingerprint changed.'));
        panel.button('Reimport GLB…').click();
        await panel.fixture.whenStable();
        expect(panel.reimportAsset).toHaveBeenCalledExactlyOnceWith('actor-id', 'original', 'C:/Models/new.glb', {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('fingerprint changed');
        expect(panel.assets).not.toHaveBeenCalled();
    });

    it('drops an open import after native workspace replacement at the same revision', async () => {
        const panel = await setup();
        panel.button('Import GLB…').click();
        await panel.fixture.whenStable();
        panel.nativeGeneration.set(18);
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.importExternalGlb).not.toHaveBeenCalled();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('workspace changed');
    });

    it('drops a source picker response after workspace replacement', async () => {
        const panel = await setup();
        let resolve!: (path: string) => void;
        panel.chooseExternalGlb.mockImplementationOnce(() => new Promise(done => resolve = done));
        panel.button('Import GLB…').click();
        panel.generation.set(2);
        resolve('C:/Models/late.glb');
        await panel.fixture.whenStable();
        expect(panel.root.querySelector('dialog[open]')).toBeNull();
        expect(panel.importExternalGlb).not.toHaveBeenCalled();
        expect(panel.root.querySelector('[role="alert"]')).toBeNull();
    });

    it('moves by asset ID and refuses to save a changed gameplay selection', async () => {
        const panel = await setup();
        panel.button('Move Asset…').click();
        await panel.fixture.whenStable();
        await panel.path('models/moved.glb');
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.moveAsset).toHaveBeenCalledExactlyOnceWith('actor-id', 'models/moved.glb', {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
        panel.button('Save Gameplay Prefab…').click();
        await panel.fixture.whenStable();
        panel.committed.mockImplementationOnce(async action => {
            panel.current.update(value => ({...value, selection: ['other']}));
            await action(); return true;
        });
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.savePrefab).not.toHaveBeenCalled();
        expect(panel.root.querySelector('[role="alert"]')?.textContent).toContain('selection changed');
    });

    it('matches native move and reimport support for legacy models and gameplay prefabs', async () => {
        const panel = await setup();
        panel.fixture.componentRef.setInput('selected', {...model, path: 'models/legacy.gltf'});
        await panel.fixture.whenStable();
        expect(panel.button('Reimport GLB…').disabled).toBe(true);
        expect(panel.button('Move Asset…').disabled).toBe(true);
        expect(panel.root.textContent).toContain('Import a GLB copy');

        panel.fixture.componentRef.setInput('selected', {...model, kind: 'prefab', path: 'prefabs/assembly.json'});
        await panel.fixture.whenStable();
        expect(panel.button('Reimport GLB…').disabled).toBe(true);
        expect(panel.button('Move Asset…').disabled).toBe(false);
        panel.button('Move Asset…').click();
        await panel.fixture.whenStable();
        await panel.path('prefabs/moved.json');
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.moveAsset).toHaveBeenCalledExactlyOnceWith('actor-id', 'prefabs/moved.json', {workspaceGeneration: 1, nativeGeneration: 17, revision: 7});
    });

    it('saves a gameplay prefab through the existing guarded endpoint and has accessible controls', async () => {
        const panel = await setup();
        panel.button('Save Gameplay Prefab…').click();
        await panel.fixture.whenStable();
        const report = await axe.run(panel.root, {rules: {'color-contrast': {enabled: false}}});
        expect(report.violations.map(violation => violation.id)).toEqual([]);
        panel.button('Apply Asset Operation').click();
        await panel.fixture.whenStable();
        expect(panel.savePrefab).toHaveBeenCalledExactlyOnceWith('gameplay.json', 1, 7);
        panel.current.update(value => ({...value, mode: 'play'}));
        await panel.fixture.whenStable();
        expect(panel.button('Import GLB…').disabled).toBe(true);
    });
});
