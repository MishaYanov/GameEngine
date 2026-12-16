import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {describe, expect, it, vi} from 'vitest';
import type {EditorCommand, Light, ProjectAssetFile} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ProbeGridBakeRequest, ProbeGridBakeResult, ProbeGridBakeScope} from '../../../../core/editor/probe-grid.models';
import {validSceneEnvironment, type SceneEnvironment} from '../../../../core/editor/sky.models';
import type {VolumetricFog} from '../../../../core/editor/volumetric-fog.models';
import {SceneEnvironmentInspector} from './scene-environment-inspector';
import {SceneEditingService} from '../scene-editing.service';

const firstGrid = '11111111-1111-4111-8111-111111111111';
const secondGrid = '22222222-2222-4222-8222-222222222222';

function pendingBake() {
    let resolve!: (value: ProbeGridBakeResult) => void;
    let reject!: (error: Error) => void;
    const promise = new Promise<ProbeGridBakeResult>((success, failure) => { resolve = success; reject = failure; });
    return {promise, resolve, reject};
}

async function probeInspector() {
    const scope = signal({scene: 'valley', revision: 7});
    const environment = signal<SceneEnvironment>({});
    const catalogueFiles = signal<readonly ProjectAssetFile[]>([]);
    const assets = vi.fn(async () => []);
    const bake = vi.fn<(_request: ProbeGridBakeRequest, _generation: number) => Promise<ProbeGridBakeResult>>();
    const cancel = vi.fn(async (_request: ProbeGridBakeScope, _generation: number) => true);
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type === 'set_scene_lighting') environment.update(value => ({...value, lighting: command.lighting}));
    });
    TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
        capabilities: () => ({commands: [{name: 'set_scene_lighting'}], probe_grid_baking: true}),
        workspaceGeneration: () => 4, execute, catalogueFiles, assets, bakeProbeGrid: bake, cancelProbeGrid: cancel,
        authoringScope: async () => ({revision: scope().revision, workspaceGeneration: 4, nativeGeneration: 9}),
        snapshot: () => ({active_scene_id: scope().scene, mode: 'edit', revision: scope().revision,
            scene_revision: scope().revision, document: {environment: environment(), lights: []}}),
    }}]});
    const fixture = TestBed.createComponent(SceneEnvironmentInspector);
    const root: HTMLElement = fixture.nativeElement;
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    root.querySelector<HTMLElement>('details summary')!.click();
    const picker = root.querySelector<HTMLInputElement>('editor-search-picker[label="Diffuse probe grid"] input')!;
    const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
    return {fixture, root, scope, catalogueFiles, assets, bake, cancel, execute, picker, button};
}

describe('Scene Environment', () => {
    it('keeps active Sky, ambient and finite sky exposure independently validated', () => {
        expect(validSceneEnvironment({active_sky: 'sky', ambient_linear: [0.1, 0.3, 0.7], sky_exposure_ev: -8})).toBe(true);
        expect(validSceneEnvironment({ambient_linear: [0, 0, 1.01]})).toBe(false);
        expect(validSceneEnvironment({sky_exposure_ev: 8.01})).toBe(false);
        expect(validSceneEnvironment({sky_exposure_ev: Infinity})).toBe(false);
    });

    it('applies separately edited ambient and sky exposure without replacing the active Sky', async () => {
        const environment = signal<SceneEnvironment>({active_sky: 'sky-object'});
        const revision = signal(16);
        const execute = vi.fn(async (command: {ambient_linear: readonly [number, number, number]; sky_exposure_ev: number}) => {
            environment.update(current => ({...current, ambient_linear: command.ambient_linear, sky_exposure_ev: command.sky_exposure_ev}));
            revision.update(value => value + 1);
        });
        TestBed.configureTestingModule({imports: [SceneEnvironmentInspector], providers: [
            {provide: EditorService, useValue: {
                    workspaceGeneration: () => 8,
                    execute,
                    capabilities: () => null,
                snapshot: () => ({active_scene_id: 'outside', revision: revision(), document: {environment: environment()}, mode: 'edit'}),
            }},
        ]});
        const fixture = TestBed.createComponent(SceneEnvironmentInspector);
        fixture.componentRef.setInput('editable', true);
        fixture.detectChanges();
        const root = fixture.nativeElement as HTMLElement;
        const field = (text: string) => Array.from(root.querySelectorAll('label'))
            .find(label => label.textContent?.includes(text))?.querySelector('input');
        const enter = (text: string, value: string) => {
            const input = field(text);
            if (!input) throw new Error(`Missing environment field ${text}`);
            input.value = value;
            input.dispatchEvent(new Event('input', {bubbles: true}));
            fixture.detectChanges();
        };
        const button = root.querySelector<HTMLButtonElement>('button');
        expect(root.querySelector('editor-scene-exposure-fields')).toBeNull();
        expect(field('Ambient red')?.value).toBe('0.25');
        const swatch = root.querySelector<HTMLInputElement>('input[type=color]')!;
        expect(swatch.value).toBe('#898989');
        swatch.value = '#8080ff';
        swatch.dispatchEvent(new Event('input'));
        fixture.detectChanges();
        expect(field('Ambient red')?.value).toBe('0.22');
        expect(Number(field('Ambient red')?.title)).toBeCloseTo(0.21586, 5);
        expect(field('Ambient blue')?.value).toBe('1.00');
        for (const channel of ['red', 'green', 'blue']) enter('Ambient ' + channel, '0.25');
        expect(field('Sky Exposure')?.value).toBe('0.00');
        enter('Sky Exposure', '9');
        expect(button?.disabled).toBe(true);
        expect(root.textContent).toContain('Sky exposure must be between');
        enter('Sky Exposure', '1.5');
        button?.click();
        await vi.waitFor(() => expect(execute).toHaveBeenLastCalledWith({
            type: 'set_scene_environment', ambient_linear: [0.25, 0.25, 0.25], sky_exposure_ev: 1.5,
        }, 8, 16));
        await fixture.whenStable();
        enter('Ambient red', '0.10');
        button?.click();
        await vi.waitFor(() => expect(execute).toHaveBeenLastCalledWith({
            type: 'set_scene_environment', ambient_linear: [0.1, 0.25, 0.25], sky_exposure_ev: 1.5,
        }, 8, 17));
        expect(environment().active_sky).toBe('sky-object');
    });

    it('scopes shadow and adaptive exposure edits to the reviewed scene revision', async () => {
        const probe = '11111111-1111-4111-8111-111111111111';
        const environment = signal<SceneEnvironment>({sky_exposure_ev: -2, lighting: {probe_grid: probe, exposure: {mode: 'legacy'}}});
        const sceneRevision = signal(7);
        const light: Light = {key: 'lamp', name: 'Lamp', kind: 'spot', position: [0, 2, 0], direction: [0, -1, 0],
            color: [1, 1, 1], intensity: 2, range: 10, spot: {inner_degrees: 0, outer_degrees: 25}};
        const lights = [light, {...light, key: 'sun', name: 'Sun', kind: 'directional', spot: undefined} as const,
            {...light, key: 'short', name: 'Short Range', kind: 'point', spot: undefined, range: 0.01} as const];
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type === 'set_scene_lighting') environment.update(value => ({...value, lighting: command.lighting}));
        });
        let intervene = true;
        TestBed.configureTestingModule({providers: [
            {provide: EditorService, useValue: {capabilities: () => ({commands: [{name: 'set_scene_lighting'}]}),
                workspaceGeneration: () => 4, execute, snapshot: () => ({
                    active_scene_id: 'valley', mode: 'edit', revision: sceneRevision() + 10, scene_revision: sceneRevision(),
                    document: {environment: environment(), lights},
                })}},
            {provide: SceneEditingService, useValue: {withCommittedEdit: async (commit: () => Promise<void>) => {
                if (intervene) { sceneRevision.set(8); intervene = false; }
                await commit();
                return true;
            }}},
        ]});
        const fixture = TestBed.createComponent(SceneEnvironmentInspector);
        const root: HTMLElement = fixture.nativeElement;
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const picker = root.querySelector<HTMLInputElement>('input[role="combobox"]')!;
        picker.click();
        await fixture.whenStable();
        const values = [...root.querySelectorAll<HTMLElement>('[role="option"]')];
        expect(values).toHaveLength(1);
        expect(values[0].textContent).toContain('Spot Light');
        values[0].click();
        const mode = root.querySelector('select')!;
        mode.value = 'adaptive';
        mode.dispatchEvent(new Event('input', {bubbles: true}));
        mode.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
        const set = async (label: string, value: string) => {
            const input = [...root.querySelectorAll('label')].find(node => node.textContent.trim() === label)!.querySelector('input')!;
            input.value = value;
            input.dispatchEvent(new Event('input', {bubbles: true}));
            await fixture.whenStable();
        };
        const apply = [...root.querySelectorAll('button')].find(button => button.textContent.trim() === 'Apply Lighting')!;
        await set('Maximum exposure (EV)', '-7');
        expect(apply.disabled).toBe(true);
        expect(root.textContent).toContain('Minimum exposure must be at most');
        await set('Maximum exposure (EV)', '2');
        await set('Brightening time (seconds)', '0.05');
        apply.click();
        await fixture.whenStable();
        expect(execute).not.toHaveBeenCalled();
        expect(root.querySelector('[role="alert"]')?.textContent).toContain('The scene changed');
        apply.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenCalledExactlyOnceWith({type: 'set_scene_lighting', lighting: {
            local_shadow_light: 'lamp', probe_grid: probe, exposure: {mode: 'adaptive', compensation_ev: 0,
                min_ev: -6, max_ev: 2, brighten_seconds: 0.05, darken_seconds: 0.5},
        }}, 4, 18);
        expect(environment().sky_exposure_ev).toBe(-2);
    });

    it('applies fog independently, validates numeric ranges, and clears fog explicitly', async () => {
        const environment = signal<SceneEnvironment>({});
        const revision = signal(7);
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type === 'set_scene_fog') {
                environment.update(current => ({...current, fog: command.fog}));
            } else if (command.type === 'set_scene_environment') {
                environment.update(current => ({
                    ...current, ambient_linear: command.ambient_linear,
                    sky_exposure_ev: command.sky_exposure_ev
                }));
            }
            revision.update(value => value + 1);
        });
        TestBed.configureTestingModule({
            imports: [SceneEnvironmentInspector], providers: [
                {
                    provide: EditorService, useValue: {
                        workspaceGeneration: () => 4, execute,
                        capabilities: () => ({commands: [{name: 'set_scene_fog'}]}),
                        snapshot: () => ({
                            active_scene_id: 'valley', revision: revision(),
                            document: {environment: environment()}, mode: 'edit'
                        }),
                    }
                },
            ]
        });
        const fixture = TestBed.createComponent(SceneEnvironmentInspector);
        fixture.componentRef.setInput('editable', true);
        fixture.detectChanges();
        const root = fixture.nativeElement as HTMLElement;
        const toggle = root.querySelector<HTMLInputElement>('input[type="checkbox"]')!;
        const [applyEnvironment, applyFog] = root.querySelectorAll<HTMLButtonElement>('button');
        const enter = (label: string, value: string) => {
            const field = [...root.querySelectorAll('label')]
                .find(node => node.textContent?.trim() === label)?.querySelector('input');
            if (!field) throw new Error('Missing ' + label);
            field.value = value;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            fixture.detectChanges();
        };
        expect(toggle.checked).toBe(false);
        expect(applyFog.disabled).toBe(true);
        expect(root.querySelector('select')).toBeNull();

        toggle.click();
        fixture.detectChanges();
        enter('Density', '-0.01');
        expect(applyFog.disabled).toBe(true);
        expect(root.textContent).toContain('Fog density must be between 0 and 1.');
        enter('Density', '0.038');
        enter('Sky Exposure (EV)', '-0.8');
        applyEnvironment.click();
        await fixture.whenStable();
        fixture.detectChanges();
        expect(execute).toHaveBeenLastCalledWith({
            type: 'set_scene_environment', ambient_linear: [0.25, 0.25, 0.25], sky_exposure_ev: -0.8,
        }, 4, 7);
        expect(toggle.checked).toBe(true);
        applyFog.click();
        await fixture.whenStable();
        fixture.detectChanges();
        expect(execute).toHaveBeenLastCalledWith({
            type: 'set_scene_fog',
            fog: {
                color_linear: [0.1, 0.15, 0.22], density: 0.038, base_height: 0,
                height_falloff: 0.06, start_distance: 4
            },
        }, 4, 8);
        expect(environment().sky_exposure_ev).toBe(-0.8);

        toggle.click();
        fixture.detectChanges();
        applyFog.click();
        await fixture.whenStable();
        expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_fog', fog: null}, 4, 9);
    });

    it('requires committed HDR and preserves analytic fog through volumetric apply, legacy fallback and explicit clear', async () => {
        const analytic = {color_linear: [0.1, 0.2, 0.3] as const, density: 0.035, base_height: -1, height_falloff: 0.1};
        const environment = signal<SceneEnvironment>({fog: analytic});
        const revision = signal(7);
        const execute = vi.fn(async (command: EditorCommand) => {
            if (command.type === 'set_scene_lighting') environment.update(current => ({...current, lighting: command.lighting}));
            if (command.type === 'set_scene_volumetric_fog') {
                environment.update(current => ({...current, volumetric_fog: command.fog}));
            }
            revision.update(value => value + 1);
        });
        TestBed.configureTestingModule({providers: [{provide: EditorService, useValue: {
            capabilities: () => ({commands: ['set_scene_lighting', 'set_scene_fog', 'set_scene_volumetric_fog'].map(name => ({name}))}),
            workspaceGeneration: () => 5, execute,
            snapshot: () => ({active_scene_id: 'valley', mode: 'edit', revision: revision(), scene_revision: revision(),
                document: {environment: environment(), lights: []}}),
        }}]});
        const fixture = TestBed.createComponent(SceneEnvironmentInspector);
        const root: HTMLElement = fixture.nativeElement;
        fixture.componentRef.setInput('editable', true);
        await fixture.whenStable();
        const control = <T extends HTMLInputElement | HTMLSelectElement>(label: string, tag: string) =>
            [...root.querySelectorAll('label')].find(node => node.firstChild?.textContent?.trim() === label)?.querySelector<T>(tag);
        const button = (label: string) => [...root.querySelectorAll('button')].find(node => node.textContent.trim() === label)!;
        const enter = async (field: HTMLSelectElement | HTMLInputElement | null | undefined, value: string) => {
            if (!field) throw new Error('Expected an available fog or exposure field.');
            field.value = value;
            field.dispatchEvent(new Event('input', {bubbles: true}));
            field.dispatchEvent(new Event('change', {bubbles: true}));
            await fixture.whenStable();
        };
        const fogMode = control<HTMLSelectElement>('Fog mode', 'select')!;
        const exposure = control<HTMLSelectElement>('Exposure mode', 'select')!;
        expect(fogMode.value).toBe('analytic');
        const density = control('Density', 'input')!;
        expect(density.value).toBe('0.04');
        expect(density.title).toBe(String(analytic.density));
        density.focus();
        density.blur();
        expect(button('Apply Fog').disabled).toBe(true);
        await enter(fogMode, 'volumetric');
        await enter(exposure, 'manual');
        expect(button('Apply Volumetric Fog').disabled).toBe(true);
        expect(root.textContent).toContain('Apply Manual or Adaptive exposure');
        expect(execute).not.toHaveBeenCalled();
        button('Apply Lighting').click();
        await fixture.whenStable();
        expect(button('Apply Volumetric Fog').disabled).toBe(false);
        await enter(control('Start distance (m)', 'input'), '1');
        await enter(control('End distance (m)', 'input'), '1.00000001');
        expect(button('Apply Volumetric Fog').disabled).toBe(true);
        expect(root.textContent).toContain('End distance must be greater');
        await enter(control('End distance (m)', 'input'), '55');
        await enter(control('Density (per metre)', 'input'), '0');
        await enter(control('Phase anisotropy', 'input'), '-0.8');
        await enter(control('Volumetric quality', 'select'), 'high');
        button('Apply Volumetric Fog').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_volumetric_fog', fog: {
            tint_linear: [0.75, 0.8, 0.9], density: 0, height_falloff: 0.06, base_height: 0,
            start_distance: 1, end_distance: 55, scattering_intensity: 0.8, phase_anisotropy: -0.8, quality: 'high',
        }}, 5, 8);
        expect(environment().fog).toBe(analytic);

        await enter(exposure, 'legacy');
        button('Apply Lighting').click();
        await fixture.whenStable();
        expect(environment().volumetric_fog?.quality).toBe('high');
        expect(fogMode.value).toBe('volumetric');
        expect(root.textContent).toContain('Legacy exposure uses analytic fog');
        expect(button('Apply Volumetric Fog').disabled).toBe(true);
        await enter(fogMode, 'analytic');
        button('Use Analytic Fog').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenLastCalledWith({type: 'set_scene_volumetric_fog', fog: null}, 5, 10);
        expect(environment().fog).toBe(analytic);
        expect(control('Density', 'input')?.value).toBe('0.04');
        expect(root.ownerDocument.activeElement).toBe(fogMode);
        await enter(control('Base height (m)', 'input'), '-2');
        button('Apply Fog').click();
        await fixture.whenStable();
        expect(execute).toHaveBeenLastCalledWith({
            type: 'set_scene_fog', fog: expect.objectContaining({density: 0.035, base_height: -2}),
        }, 5, 11);
    });

    it('validates omitted and inactive profiles while rejecting invalid native fog fields', () => {
        const profile: VolumetricFog = {tint_linear: [1, 0.1, 0], density: 0, height_falloff: 1, base_height: -25,
            start_distance: 0, end_distance: 8, scattering_intensity: 1, phase_anisotropy: -0.8, quality: 'high'};
        expect(validSceneEnvironment({})).toBe(true);
        expect(validSceneEnvironment({volumetric_fog: null})).toBe(true);
        expect(validSceneEnvironment({volumetric_fog: profile})).toBe(true);
        expect(validSceneEnvironment({volumetric_fog: {...profile, phase_anisotropy: Math.fround(-0.8)}})).toBe(true);
        for (const fog of [{...profile, density: Infinity}, {...profile, start_distance: -1},
            {...profile, start_distance: 1, end_distance: 1.00000001}, {...profile, base_height: 1e40},
            {...profile, phase_anisotropy: 0.81}, {...profile, tint_linear: [1.1, 1, 0]}, {...profile, quality: 'ultra'},
            {...profile, steps: 32}]) {
            expect(validSceneEnvironment({volumetric_fog: fog})).toBe(false);
        }
    });

    it('selects a new bake with a pending catalog refresh and applies it as a separate scene step', async () => {
        const editor = await probeInspector();
        const result = pendingBake();
        editor.bake.mockReturnValueOnce(result.promise);
        const bake = editor.button('Bake Probe Grid');
        const apply = editor.button('Apply Lighting');
        const samplesX = [...editor.root.querySelectorAll('label')].find(label => label.textContent.trim() === 'Samples X')!
            .querySelector('input')!;
        const enter = async (value: string) => {
            samplesX.value = value;
            samplesX.dispatchEvent(new Event('input', {bubbles: true}));
            await editor.fixture.whenStable();
        };
        await enter('17');
        expect(bake.disabled).toBe(true);
        await enter('5');
        bake.click();
        await editor.fixture.whenStable();
        expect(editor.bake).toHaveBeenCalledExactlyOnceWith({scene_id: 'valley', expected_generation: 9, expected_revision: 7,
            request_id: expect.stringMatching(/^[0-9a-f-]{36}$/), min: [-5, 0, -5], max: [5, 5, 5], dimensions: [5, 4, 4],
        }, 4);
        expect(bake.disabled).toBe(true);
        expect(apply.disabled).toBe(true);
        result.resolve({asset_id: firstGrid, samples: 80});
        await vi.waitFor(() => expect(editor.picker.value).toBe('Newly baked probe grid'));
        expect(editor.root.textContent).toContain('Baked 80 probes. Apply Lighting to use the grid.');
        expect(editor.assets).toHaveBeenCalledTimes(2);
        expect(editor.execute).not.toHaveBeenCalled();

        editor.catalogueFiles.set([{name: 'Valley bake', path: 'lighting/valley.probe-grid', kind: 'probe_grid', asset_id: firstGrid}]);
        await editor.fixture.whenStable();
        expect(editor.picker.value).toBe('Valley bake');
        apply.click();
        await editor.fixture.whenStable();
        expect(editor.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_scene_lighting',
            lighting: {probe_grid: firstGrid, exposure: {mode: 'legacy'}},
        }, 4, 7);
    });

    it('cancels the exact stale request and rejects its late result after another scene starts a bake', async () => {
        const editor = await probeInspector();
        const first = pendingBake();
        const second = pendingBake();
        editor.bake.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
        editor.button('Bake Probe Grid').click();
        await editor.fixture.whenStable();
        const firstRequest = editor.bake.mock.calls[0][0];
        editor.scope.set({scene: 'courtyard', revision: 8});
        await editor.fixture.whenStable();
        expect(editor.cancel).toHaveBeenCalledExactlyOnceWith({scene_id: 'valley', expected_generation: 9, expected_revision: 7,
            request_id: firstRequest.request_id,
        }, 4);
        editor.button('Bake Probe Grid').click();
        await editor.fixture.whenStable();
        const secondRequest = editor.bake.mock.calls[1][0];
        expect(secondRequest.scene_id).toBe('courtyard');
        expect(secondRequest.request_id).not.toBe(firstRequest.request_id);
        first.resolve({asset_id: firstGrid, samples: 64});
        await editor.fixture.whenStable();
        expect(editor.picker.value).toBe('');
        expect(editor.button('Bake Probe Grid').disabled).toBe(true);
        expect(editor.button('Apply Lighting').disabled).toBe(true);
        second.resolve({asset_id: secondGrid, samples: 64});
        await vi.waitFor(() => expect(editor.button('Apply Lighting').disabled).toBe(false));
        editor.button('Apply Lighting').click();
        await editor.fixture.whenStable();
        expect(editor.execute).toHaveBeenCalledExactlyOnceWith({type: 'set_scene_lighting',
            lighting: {probe_grid: secondGrid, exposure: {mode: 'legacy'}},
        }, 4, 8);
    });

    it('cancels without assigning a late result and leaves native bake diagnostics visible for retry', async () => {
        const editor = await probeInspector();
        const late = pendingBake();
        editor.bake.mockReturnValueOnce(late.promise).mockRejectedValueOnce(new Error('No eligible static geometry.'));
        editor.button('Bake Probe Grid').click();
        await editor.fixture.whenStable();
        editor.button('Cancel Probe Bake').click();
        await editor.fixture.whenStable();
        expect(editor.cancel).toHaveBeenCalledExactlyOnceWith({scene_id: 'valley', expected_generation: 9, expected_revision: 7,
            request_id: editor.bake.mock.calls[0][0].request_id,
        }, 4);
        late.resolve({asset_id: firstGrid, samples: 64});
        await editor.fixture.whenStable();
        expect(editor.root.textContent).toContain('Probe bake canceled.');
        expect(editor.picker.value).toBe('');
        expect(editor.button('Apply Lighting').disabled).toBe(true);
        editor.button('Bake Probe Grid').click();
        await editor.fixture.whenStable();
        expect(editor.root.querySelector('editor-scene-probe-baker [role="alert"]')?.textContent).toContain('No eligible static geometry.');
        expect(editor.button('Bake Probe Grid').disabled).toBe(false);
        expect(editor.execute).not.toHaveBeenCalled();
    });
});
