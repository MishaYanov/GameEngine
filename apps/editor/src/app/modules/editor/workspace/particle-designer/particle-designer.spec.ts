import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {
    EditorCommand,
    EditorSnapshot,
    ParticleEmitterComponent,
    SceneEntity
} from '../../../../core/editor/editor.models';
import type {LinkedPropAddress} from '../../../../core/editor/linked-prefabs.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import type {InspectorSubject} from '../inspector-panel/inspector-subject';
import {ScopedPaneRequests} from '../scoped-pane-request';
import {WorkspaceDraftReview} from '../workspace-draft-review';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {DEFAULT_PARTICLE_EMITTER, validParticleEmitterSettings} from '../../../../core/editor/particle-emitter.models';
import {LAYOUT_PREFERENCES_STORAGE} from '../../../../shared/services/layout-preferences-storage';
import {SceneEditingService} from '../scene-editing.service';
import {ParticleDesigner} from './particle-designer';
import {ParticleDesignerSession} from './particle-designer-session';
import {draftFromSettings, PARTICLE_PRESETS, particlePresetLabel, settingsFromDraft} from './particle-designer.models';
import {ParticlePreview} from './particle-preview';

const emitter: ParticleEmitterComponent = {id: 'fixture-emitter', enabled: true, settings: DEFAULT_PARTICLE_EMITTER};
const spriteAsset = 'f7f0837e-3fe5-4679-94ab-707cdf7323d2';
const importedSprite = 'c2ba36a0-851c-4144-b1f7-e1057a649656';
const entity: SceneEntity = {
    key: 'mist', name: 'Mist', model_path: '', renderable: false,
    transform: {position: [0, 0, 0], rotation: [0, 0, 0], scale: [1, 1, 1]},
    particle_emitter: emitter,
};

type DraftSnapshot = Pick<EditorSnapshot, 'mode' | 'revision' | 'active_scene_id' | 'scene_revision' | 'selection'> & {
    document: Pick<EditorSnapshot['document'], 'entities'>;
};

describe('Particle Designer', () => {
    const prototype = HTMLDialogElement.prototype;
    const originalShow = Object.getOwnPropertyDescriptor(prototype, 'showModal');
    const originalClose = Object.getOwnPropertyDescriptor(prototype, 'close');

    beforeAll(() => {
        Object.defineProperty(prototype, 'showModal', {
            configurable: true, value(this: HTMLDialogElement) {
                this.setAttribute('open', '');
            },
        });
        Object.defineProperty(prototype, 'close', {
            configurable: true,
            value(this: HTMLDialogElement) {
                this.removeAttribute('open');
                this.dispatchEvent(new Event('close'));
            },
        });
    });

    afterAll(() => {
        if (originalShow) Object.defineProperty(prototype, 'showModal', originalShow);
        else Reflect.deleteProperty(prototype, 'showModal');
        if (originalClose) Object.defineProperty(prototype, 'close', originalClose);
        else Reflect.deleteProperty(prototype, 'close');
    });

    afterEach(() => vi.restoreAllMocks());

    async function setup(open = true) {
        vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(null);
        const snapshot = signal<DraftSnapshot>({
            mode: 'edit', revision: 8, active_scene_id: 'yard', scene_revision: 3, selection: [entity.key],
            document: {entities: [entity]},
        });
        const workspaceGeneration = signal(2);
        const save = vi.fn(async () => snapshot());
        const inspectLinkedPropAddress = vi.fn(async (): Promise<LinkedPropAddress | null> => null);
        const queueOccupancy = signal(0);
        const particleSprite = vi.fn(async () => {
            queueOccupancy();
            return new Blob();
        });
        const catalogueFiles = signal([{asset_id: spriteAsset, kind: 'texture', path: 'textures/mist.png'}]);
        const chooseParticlePng = vi.fn(async (): Promise<string | null> => 'D:/source/New smoke.png');
        const assets = vi.fn(async () => []);
        const authoringScope = vi.fn(async (): Promise<WorkspaceAssetScope> => ({
            workspaceGeneration: 2, nativeGeneration: 17, revision: snapshot().revision,
        }));
        const importParticleSprite = vi.fn(async (_source: string, path: string, _scope: WorkspaceAssetScope) => {
            catalogueFiles.update(files => [...files, {asset_id: importedSprite, path, kind: 'texture'}]);
            snapshot.update(current => ({...current, revision: current.revision + 1}));
            return {asset: {asset_id: importedSprite}, snapshot: snapshot()};
        });
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type !== 'replace_component' || command.component.data.kind !== 'particle_emitter') {
                throw new Error('Unexpected command');
            }
            const {id, enabled, data: {settings}} = command.component;
            snapshot.update(current => ({
                ...current, revision: current.revision + 1,
                document: {entities: [{...entity, particle_emitter: {id, enabled, settings}}]},
            }));
            return snapshot();
        });
        TestBed.configureTestingModule({
            providers: [
                {provide: LAYOUT_PREFERENCES_STORAGE, useValue: {load: vi.fn(async () => ({})), save: vi.fn()}},
                {
                    provide: EditorService, useValue: {
                        snapshot, workspaceGeneration, execute, save, inspectLinkedPropAddress,
                        particleSprite, catalogueFiles, nativeAvailable: true, chooseParticlePng,
                        importParticleSprite, authoringScope, assets,
                    }
                },
                {provide: ViewportEditorService, useValue: {state: signal({workspace_generation: 17})}},
                ScopedPaneRequests, WorkspaceDraftReview,
                {
                    provide: SceneEditingService, useValue: {
                        ready: () => true, error: () => null,
                        withCommittedEdit: async (write: () => Promise<void>) => {
                            await write();
                            return true;
                        },
                    }
                },
                ParticleDesignerSession,
            ]
        });
        const fixture = TestBed.createComponent(ParticleDesigner);
        const root = fixture.nativeElement as HTMLElement;
        const session = TestBed.inject(ParticleDesignerSession);
        const opener = document.createElement('button');
        root.append(opener);
        opener.focus();
        await fixture.whenStable();
        if (open) expect(await session.openSelected(entity.key)).toBe(true);
        await fixture.whenStable();
        const button = (name: string) => [...root.querySelectorAll('button')].find(item =>
            item.textContent?.trim() === name || item.getAttribute('aria-label') === name)!;
        const click = async (name: string) => {
            button(name).click();
            await fixture.whenStable();
        };
        const changePreset = async (name: string) => {
            const select = root.querySelector('select')!;
            select.value = name;
            select.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        return {
            fixture,
            root,
            session,
            snapshot,
            workspaceGeneration,
            execute,
            save,
            button,
            click,
            changePreset,
            opener,
            queueOccupancy,
            particleSprite,
            chooseParticlePng,
            importParticleSprite,
            authoringScope,
            catalogueFiles,
            inspectLinkedPropAddress, reviews: TestBed.inject(WorkspaceDraftReview)};
    }

    it('writes the revision containing the particle draft when Save to Disk is used', async () => {
        const p = await setup();
        const preset = p.root.querySelector<HTMLSelectElement>('select')!;
        const option = [...preset.options].find(item => item.value && item.value !== preset.value)!;
        await p.changePreset(option.value);
        await p.click('Save to Disk');
        expect(p.execute).toHaveBeenCalledOnce();
        expect(p.save).toHaveBeenCalledExactlyOnceWith(2, p.snapshot().revision);
        expect(p.root.textContent).toContain('Particle settings saved to disk.');
    });

    it('opens only the clicked emitter after review and rejects stale selection', async () => {
        const {session, snapshot, reviews} = await setup(false);
        const subject: InspectorSubject = {address: {kind: 'scene', scene: 'yard', object: entity.key},
            scope: {workspaceGeneration: 2, nativeGeneration: 17, revision: 8}, contentRevision: 3, access: 'scene-edit'};
        expect(await session.openScoped(subject, entity.key, 'unknown-component')).toBe(false);
        reviews.setReviewers([() => {
            snapshot.update(current => ({...current, selection: ['other']}));
            return true;
        }]);
        expect(await session.openScoped(subject, entity.key, emitter.id)).toBe(false);
        expect(session.active()).toBe(false);
    });

    it('validates exact linked member addresses and applies a supported override', async () => {
        const {session, snapshot, inspectLinkedPropAddress, execute} = await setup(false);
        const address = {kind: 'object', placement_path: ['child-placement'], source_entity: 'source-mist'} as const;
        const root: SceneEntity = {...entity, key: 'linked-root', particle_emitter: null,
            linked_prefab: {source: {source_id: 'prop', path: 'props/yard.prefab.json'}, bindings: {}}};
        snapshot.update(current => ({...current, document: {entities: [root, {...entity, parent: root.key}]}}));
        const subject: InspectorSubject = {address: {kind: 'linked', scene: 'yard', root: root.key, address},
            scope: {workspaceGeneration: 2, nativeGeneration: 17, revision: 8}, contentRevision: 3, access: 'linked-overrides'};
        const reply = {root_key: root.key, entity_key: entity.key, scene_id: 'yard', address};
        inspectLinkedPropAddress.mockResolvedValueOnce({...reply, address: {...address, source_entity: 'wrong-source'}});
        expect(await session.openScoped(subject, entity.key, emitter.id)).toBe(false);
        expect(await session.openScoped({...subject, access: 'read-only'}, entity.key, emitter.id)).toBe(false);
        inspectLinkedPropAddress.mockResolvedValue(reply);
        expect(await session.openScoped(subject, entity.key, emitter.id)).toBe(true);
        session.pickPreset('Sparks');
        await session.apply();
        expect(inspectLinkedPropAddress).toHaveBeenCalledTimes(3);
        expect(execute).toHaveBeenCalledExactlyOnceWith(expect.objectContaining({
            type: 'replace_component', key: entity.key,
        }), 2, 8);
    });

    it('applies a previewed preset as one revisioned component replacement', async () => {
        const {root, session, button, click, changePreset, execute, snapshot} = await setup();
        expect(root.textContent).toContain('Emitter on Mist');
        expect(root.querySelector('canvas[aria-label="Animated particle preview"]')).not.toBeNull();
        expect(button('Apply').disabled).toBe(true);
        await changePreset('Fountain');
        expect(execute).not.toHaveBeenCalled();
        expect(session.candidate()).toEqual(PARTICLE_PRESETS[1].settings);
        await click('Pause');
        expect(button('Play')).toBeDefined();
        await click('Restart');
        await click('Apply');
        expect(execute).toHaveBeenCalledExactlyOnceWith({
            type: 'replace_component',
            key: 'mist',
            component: {
                id: 'fixture-emitter', schema_version: 1, enabled: true,
                data: {kind: 'particle_emitter', settings: PARTICLE_PRESETS[1].settings},
            },
        }, 2, 8);
        expect(snapshot().revision).toBe(9);
        expect(button('Apply').disabled).toBe(true);
    });

    it('applies a lifetime curve and rejects duplicate times before sending an edit', async () => {
        const p = await setup();
        const label = Array.from(p.root.querySelectorAll('label')).find(value => value.textContent.includes('Use lifetime curve'))!;
        label.querySelector('input')!.click();
        await p.fixture.whenStable();
        await p.click('Add key');
        expect(p.session.candidate()?.lifetime_curve?.map(key => key.time)).toEqual([0, 0.5, 1]);
        const middle = [...p.root.querySelectorAll('fieldset.lifetime-key')][1];
        const fields = middle.querySelectorAll<HTMLInputElement>('input');
        const enter = async (index: number, text: string) => {
            fields[index].value = text;
            fields[index].dispatchEvent(new Event('input', {bubbles: true}));
            await p.fixture.whenStable();
        };
        await enter(0, '0');
        expect(p.session.candidate()).toBeNull();
        expect(p.button('Apply').disabled).toBe(true);
        await enter(0, '0.5');
        await enter(2, '0.3');
        const curve = p.session.candidate()!.lifetime_curve!;
        const preview = new ParticlePreview({...DEFAULT_PARTICLE_EMITTER, lifetime_curve: curve,
            rate_per_second: 60, lifetime_seconds: 1});
        for (let count = 0; count < 8; count++) preview.advance(0.1);
        const sample = [...preview.positions()].find(value => value.time === 0.5)!;
        expect(sample.opacity).toBeCloseTo(0.3);
        expect(sample.size).toBeCloseTo(DEFAULT_PARTICLE_EMITTER.size * curve[1].size_scale);
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings.lifetime_curve).toEqual(curve);
    });

    it('reviews a catalogued PNG and saves its identity with trail retirement', async () => {
        const p = await setup();
        const sprite = p.root.querySelector<HTMLSelectElement>('editor-particle-sprite-picker select')!;
        sprite.value = spriteAsset;
        sprite.dispatchEvent(new Event('change', {bubbles: true}));
        await p.fixture.whenStable();
        expect(p.particleSprite).toHaveBeenCalledWith(spriteAsset, 2, 8);
        expect(p.session.spritePreview()).toBeInstanceOf(Blob);
        const retire = [...p.root.querySelectorAll('label')].find(label => label.textContent.includes('Keep trail after despawn'))!;
        retire.querySelector('input')!.click();
        await p.fixture.whenStable();
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings).toEqual({
            ...DEFAULT_PARTICLE_EMITTER, sprite_asset_id: spriteAsset, linger_on_despawn: true,
        });
    });

    it('keeps an assigned native sprite selected and previews it if the catalogue has no matching option', async () => {
        const p = await setup(false);
        p.catalogueFiles.set([]);
        const settings = {...DEFAULT_PARTICLE_EMITTER, sprite_asset_id: spriteAsset};
        p.snapshot.update(current => ({...current,
            document: {entities: [{...entity, particle_emitter: {...emitter, settings}}]},
        }));
        expect(await p.session.openSelected(entity.key)).toBe(true);
        await p.fixture.whenStable();
        const picker = p.root.querySelector<HTMLSelectElement>('editor-particle-sprite-picker select')!;
        expect(picker.value).toBe(spriteAsset);
        expect(picker.selectedOptions[0]?.textContent).toBe('Assigned PNG');
        expect(p.particleSprite).toHaveBeenCalledWith(spriteAsset, 2, 8);
        expect(p.session.spritePreview()).toBeInstanceOf(Blob);
        expect(p.session.dirty()).toBe(false);
        p.queueOccupancy.set(1);
        await p.fixture.whenStable();
        expect(p.particleSprite).toHaveBeenCalledOnce();
    });

    it('imports a PNG at a free path, previews it and assigns it only when applied', async () => {
        const p = await setup();
        p.catalogueFiles.update(files => [...files, {asset_id: 'already-used', kind: 'texture', path: 'New-smoke.png'}]);
        await p.click('Import sprite PNG…');
        expect(p.chooseParticlePng).toHaveBeenCalledOnce();
        expect(p.authoringScope).toHaveBeenCalledWith(2);
        expect(p.importParticleSprite).toHaveBeenCalledExactlyOnceWith('D:/source/New smoke.png', 'New-smoke-2.png',
            {workspaceGeneration: 2, nativeGeneration: 17, revision: 8});
        expect(p.particleSprite).toHaveBeenCalledWith(importedSprite, 2, 9);
        expect(p.root.querySelector('editor-particle-sprite-picker select')?.getAttribute('value') ??
            p.root.querySelector<HTMLSelectElement>('editor-particle-sprite-picker select')?.value).toBe(importedSprite);
        expect(p.execute).not.toHaveBeenCalled();
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings).toEqual({
            ...DEFAULT_PARTICLE_EMITTER, sprite_asset_id: importedSprite, sprite_blend: 'alpha',
        });
    });

    it('leaves the draft clean on PNG dialog cancel and closes immediately', async () => {
        const p = await setup();
        p.chooseParticlePng.mockResolvedValueOnce(null);
        await p.click('Import sprite PNG…');
        expect(p.importParticleSprite).not.toHaveBeenCalled();
        expect(p.session.dirty()).toBe(false);
        await p.click('Close');
        expect(p.root.querySelector('dialog[open]')).toBeNull();
        expect(document.activeElement).toBe(p.opener);
    });

    it('ignores a PNG result if its workspace changes while the picker is open', async () => {
        const p = await setup();
        let select!: (file: string) => void;
        p.chooseParticlePng.mockImplementationOnce(() => new Promise(resolve => { select = resolve; }));
        const choosing = p.session.importSprite();
        p.workspaceGeneration.set(3);
        select('D:/source/stale.png');
        await choosing;
        expect(p.importParticleSprite).not.toHaveBeenCalled();
        expect(p.session.draft().sprite_asset_id).toBe('');
        expect(p.session.pending()).toBe(false);
    });

    it('keeps an emitter on environment time through a preset change and validates the optional flag', async () => {
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, environment_time: false})).toBe(true);
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, environment_time: 1})).toBe(false);
        const p = await setup();
        const toggle = [...p.root.querySelectorAll('label')].find(label =>
            label.textContent.includes('Use environment time'))!.querySelector('input')!;
        expect(toggle.checked).toBe(false);
        toggle.click();
        await p.fixture.whenStable();
        expect(p.session.dirty()).toBe(true);
        p.session.pickPreset('Fountain');
        await p.fixture.whenStable();
        expect(toggle.checked).toBe(true);
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings)
            .toStrictEqual({...PARTICLE_PRESETS[1].settings, environment_time: true});
    });

    it('assigns world-space emission and preserves its launch direction across presets', async () => {
        const p = await setup();
        const selectField = (label: string) => [...p.root.querySelectorAll('label')].find(field =>
            field.textContent.includes(label))!.querySelector('select')!;
        const space = selectField('Simulation Space');
        expect(space.value).toBe('');
        expect([...space.options].filter(option => !option.disabled).map(option => option.value))
            .toEqual(['world', 'object']);
        space.value = 'world';
        space.dispatchEvent(new Event('input', {bubbles: true}));
        const direction = selectField('Launch Direction');
        direction.value = 'down';
        direction.dispatchEvent(new Event('input', {bubbles: true}));
        await p.fixture.whenStable();

        expect(p.root.textContent).toContain('move independently of the emitter');
        p.session.pickPreset('Fountain');
        await p.fixture.whenStable();
        await p.click('Apply');
        expect(p.execute).toHaveBeenCalledWith(expect.objectContaining({
            type: 'replace_component',
            component: expect.objectContaining({
                data: {
                    kind: 'particle_emitter', settings: {
                        ...PARTICLE_PRESETS[1].settings, simulation_space: 'world', emission_direction: 'down',
                    }
                }
            }),
        }), 2, 8);
    });

    it('edits a disc radius, preserves it across a preset and reopens it from a saved component', async () => {
        const p = await setup();
        const shape = [...p.root.querySelectorAll('select')].find(select =>
            [...select.options].some(option => option.value === 'disc'))!;
        const radiusField = () => [...p.root.querySelectorAll('label')]
            .find(label => label.textContent.includes('Radius (m)'))?.querySelector('input');
        const selectShape = async (value: string) => {
            shape.value = value;
            shape.dispatchEvent(new Event('input', {bubbles: true}));
            await p.fixture.whenStable();
        };
        const setRadius = async (value: string) => {
            const field = radiusField()!;
            field.value = value;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            await p.fixture.whenStable();
        };
        expect(shape.value).toBe('point');
        expect(radiusField()).toBeUndefined();
        await selectShape('disc');
        for (const value of ['0', '-1', '1001', '1e-200']) {
            await setRadius(value);
            expect(radiusField()?.getAttribute('aria-invalid')).toBe('true');
            expect(p.button('Apply').disabled).toBe(true);
        }
        await setRadius('16.5');
        expect(radiusField()?.getAttribute('aria-invalid')).toBeNull();
        await p.changePreset('Fountain');
        expect(radiusField()?.value).toBe('16.5');
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings).toEqual({
            ...PARTICLE_PRESETS[1].settings, spawn_radius: 16.5,
        });
        p.session.discardAndClose();
        await p.fixture.whenStable();
        expect(await p.session.openSelected(entity.key)).toBe(true);
        await p.fixture.whenStable();
        expect(radiusField()?.value).toBe('16.50');
        const reopenedShape = [...p.root.querySelectorAll('select')].find(select =>
            [...select.options].some(option => option.value === 'disc'))!;
        expect(reopenedShape.value).toBe('disc');
        reopenedShape.value = 'point';
        reopenedShape.dispatchEvent(new Event('input', {bubbles: true}));
        await p.fixture.whenStable();
        expect(radiusField()).toBeUndefined();
        await p.click('Apply');
        expect(p.snapshot().document.entities[0].particle_emitter?.settings).toEqual(PARTICLE_PRESETS[1].settings);
    });

    it('protects an unsaved draft on project departure and restores focus when discarded', async () => {
        const {fixture, root, session, changePreset, click, execute, opener, button} = await setup();
        await changePreset('Sparks');
        button('Pause').focus();
        expect(session.canLeaveProject()).toBe(false);
        await fixture.whenStable();
        expect(root.textContent).toContain('Unsaved particle settings');
        await click('Keep Editing');
        expect(root.querySelector('dialog[open]')).not.toBeNull();
        const cancel = new Event('cancel', {cancelable: true});
        root.querySelector('dialog')!.dispatchEvent(cancel);
        await fixture.whenStable();
        await click('Discard and Close');
        expect(execute).not.toHaveBeenCalled();
        expect(root.querySelector('dialog[open]')).toBeNull();
        expect(document.activeElement).toBe(opener);
    });

    it('blocks invalid or stale drafts and leaves the user free to discard them', async () => {
        const {
            fixture,
            root,
            session,
            snapshot,
            workspaceGeneration,
            execute,
            button,
            click,
            changePreset
        } = await setup();
        const field = [...root.querySelectorAll('label')].find(label => label.textContent?.includes('Random seed'))!.querySelector('input')!;
        field.value = '4294967296';
        field.dispatchEvent(new Event('input', {bubbles: true}));
        await fixture.whenStable();
        expect(button('Apply').disabled).toBe(true);
        expect(field.getAttribute('aria-invalid')).toBe('true');
        await changePreset('Fountain');
        snapshot.update(current => ({...current, document: {entities: [{...entity, particle_emitter: null}]}}));
        await fixture.whenStable();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('emitter is no longer on this object');
        expect(button('Apply').disabled).toBe(true);
        workspaceGeneration.set(3);
        await fixture.whenStable();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('project or scene changed');
        expect(session.canLeaveProject()).toBe(false);
        await fixture.whenStable();
        await click('Discard and Close');
        expect(session.canLeaveProject()).toBe(true);
        expect(execute).not.toHaveBeenCalled();
    });
});

describe('Particle preview step', () => {
    it('round-trips rain collision and pool limits, and caps active preview slots', () => {
        const settings = {...DEFAULT_PARTICLE_EMITTER, rate_per_second: 128, pool_capacity: 3,
            collision: {layers: 8, mask: 6, require_open_sky: true}};
        const draft = draftFromSettings(settings);
        expect(settingsFromDraft(draft, settings.color)).toMatchObject({pool_capacity: 3, collision: settings.collision});
        const preview = new ParticlePreview(settings);
        for (let step = 0; step < 100; step++) preview.advance(1 / 60);
        expect([...preview.positions()]).toHaveLength(3);
        draft.physics.capacity = '193';
        expect(settingsFromDraft(draft, settings.color)).toBeNull();
        draft.physics.pooled = false;
        draft.physics.collides = false;
        const without = settingsFromDraft(draft, settings.color);
        expect(without?.pool_capacity).toBeUndefined();
        expect(without?.collision).toBeUndefined();
    });
    it('identifies preset values serialized by the native f32 runtime', () => {
        const settings = PARTICLE_PRESETS[1].settings;
        expect(particlePresetLabel({...settings, size: Math.fround(settings.size),
            color: [Math.fround(settings.color[0]), .75, 1]})).toBe('Fountain');
        expect(particlePresetLabel({...settings, size: .22})).toBe('');
    });
    it('validates legacy point emitters and spreads new particle origins inside the disc', () => {
        expect(validParticleEmitterSettings(DEFAULT_PARTICLE_EMITTER)).toBe(true);
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, spawn_radius: 0})).toBe(true);
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, spawn_radius: 1000})).toBe(true);
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, spawn_radius: 1001})).toBe(false);
        expect(validParticleEmitterSettings({...DEFAULT_PARTICLE_EMITTER, spawn_radius: NaN})).toBe(false);

        const still = {...DEFAULT_PARTICLE_EMITTER, speed: 0, gravity: 0, rate_per_second: 120};
        const point = new ParticlePreview(still);
        const disc = new ParticlePreview({...still, spawn_radius: 4});
        for (let index = 0; index < 30; index++) {
            point.advance(1 / 60);
            disc.advance(1 / 60);
        }
        expect([...point.positions()].every(({x, y, z}) => x === 0 && y === 0 && z === 0)).toBe(true);
        const positions = [...disc.positions()];
        expect(positions).toHaveLength(60);
        expect(positions.every(({x, y, z}) => y === 0 && Math.hypot(x, z) <= 4)).toBe(true);
        expect(positions.some(({x, z}) => Math.hypot(x, z) > 3)).toBe(true);
    });

    it('launches preview particles downward while retaining the horizontal disc', () => {
        const settings = {...DEFAULT_PARTICLE_EMITTER, speed: 9, spread_degrees: 0, gravity: 0, spawn_radius: 2};
        const preview = new ParticlePreview({...settings, simulation_space: 'world', emission_direction: 'down'});
        for (let index = 0; index < 30; index++) preview.advance(1 / 60);

        const positions = [...preview.positions()];
        expect(positions.every(({x, y, z}) => y <= 0 && Math.hypot(x, z) <= 2)).toBe(true);
        expect(positions.some(({y}) => y < -3)).toBe(true);
        expect(validParticleEmitterSettings({...settings, simulation_space: 'invalid'})).toBe(false);
        expect(validParticleEmitterSettings({...settings, emission_direction: 'left'})).toBe(false);
    });

    it('matches fixed-step grouping, uses its seed and caps active particles', () => {
        const settings = {...PARTICLE_PRESETS[1].settings, rate_per_second: 128, lifetime_seconds: 10};
        const individual = new ParticlePreview(settings);
        const grouped = new ParticlePreview(settings);
        const reseeded = new ParticlePreview({...settings, seed: settings.seed + 1});
        for (let index = 0; index < 240; index++) {
            individual.advance(1 / 60);
            reseeded.advance(1 / 60);
        }
        for (let index = 0; index < 120; index++) grouped.advance(2 / 60);
        const particles = [...individual.positions()];
        expect(particles).toHaveLength(192);
        expect([...grouped.positions()]).toEqual(particles);
        expect([...reseeded.positions()]).not.toEqual(particles);
    });

    it('plays a row-major grid from birth and holds the final frame or loops', () => {
        const sprite_sheet = {columns: 2, rows: 2, frame_count: 3, frames_per_second: 60, playback: 'once'} as const;
        const settings = {...DEFAULT_PARTICLE_EMITTER, sprite_asset_id: spriteAsset, sprite_sheet,
            rate_per_second: 60, sprite_blend: 'alpha'} as const;
        expect(validParticleEmitterSettings(settings)).toBe(true);
        expect(validParticleEmitterSettings({...settings, sprite_sheet: {...sprite_sheet, frame_count: 5}})).toBe(false);
        expect(settingsFromDraft(draftFromSettings(settings), settings.color)).toEqual(settings);
        const once = new ParticlePreview(settings);
        const loop = new ParticlePreview({...settings, sprite_sheet: {...sprite_sheet, playback: 'loop'}});
        for (let step = 0; step < 6; step++) {
            once.advance(1 / 60);
            loop.advance(1 / 60);
        }
        expect([...once.positions()].map(particle => particle.frame)).toEqual([2, 2, 2, 2, 1, 0]);
        expect([...loop.positions()].map(particle => particle.frame)).toEqual([2, 1, 0, 2, 1, 0]);
    });

    it('varies size and rotation deterministically without reseeding legacy motion', () => {
        const settings = {...DEFAULT_PARTICLE_EMITTER, rate_per_second: 60, lifetime_seconds: 2,
            variation: {speed: 0, lifetime: 0, size: .5, rotation_degrees: 45}};
        const draft = draftFromSettings(settings);
        expect(settingsFromDraft(draft, settings.color)).toEqual(settings);
        const first = new ParticlePreview(settings);
        const second = new ParticlePreview(settings);
        const without = new ParticlePreview({...settings, variation: undefined});
        for (let step = 0; step < 12; step++) {
            first.advance(1 / 60);
            second.advance(1 / 60);
            without.advance(1 / 60);
        }
        expect([...first.positions()]).toEqual([...second.positions()]);
        const positions = (preview: ParticlePreview) => [...preview.positions()].map(({x, y, z}) => [x, y, z]);
        expect(positions(first)).toEqual(positions(without));
        expect(new Set([...first.positions()].map(particle => particle.rotation)).size).toBeGreaterThan(1);
        expect([...first.positions()].some(particle => Math.abs(particle.rotation) > 0)).toBe(true);
    });
});
