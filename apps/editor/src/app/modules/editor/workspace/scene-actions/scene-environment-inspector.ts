import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, effect, ElementRef, inject, input, linkedSignal, signal, untracked, viewChild} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {EditorCommand} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {parseF32} from '../../../../core/editor/authoring-number';
import {DEFAULT_AMBIENT, SKY_EXPOSURE_LIMIT, type SceneFog} from '../../../../core/editor/sky.models';
import {
    canCastLocalShadow, LIGHT_KIND_LABELS, type SceneExposure, type SceneLighting, SCENE_LIGHTING_COMMAND,
} from '../../../../core/editor/lighting.models';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import type {ProbeGridBakeResult} from '../../../../core/editor/probe-grid.models';
import {type VolumetricFog, VOLUMETRIC_FOG_COMMAND} from '../../../../core/editor/volumetric-fog.models';
import {POST_PROCESS_COMMAND, postProcessActive} from '../../../../core/editor/post-process.models';
import {skyColorDraft, skyColorFromDraft} from '../components/sky-component-draft';
import {LinearColorField} from './linear-color-field';
import {SceneEditingService} from '../scene-editing.service';
import {SceneAcousticsEditor} from '../audio-source/scene-acoustics-editor';
import {exposureDraft, exposureValues} from './exposure-draft';
import {SceneExposureFields} from './scene-exposure-fields';
import {equalPostProcess, POST_PROCESS_FIELDS, postProcessCandidate, postProcessDraft} from './post-process-draft';
import {SceneProbeBaker} from './scene-probe-baker';
import {volumetricFogDraft, volumetricFogFromDraft} from './volumetric-fog-draft';
import {VolumetricFogFields} from './volumetric-fog-fields';

const DEFAULT_FOG = {
    color_linear: [0.1, 0.15, 0.22],
    density: 0.025,
    base_height: 0,
    height_falloff: 0.06,
    start_distance: 4,
} as const satisfies Required<SceneFog>;

@Component({
    selector: 'editor-scene-environment-inspector',
    imports: [DecimalField, DecimalValidation, FormField, EditorSearchPicker, SceneExposureFields, SceneProbeBaker, VolumetricFogFields, LinearColorField, SceneAcousticsEditor],
    templateUrl: './scene-environment-inspector.html',
    styleUrl: './scene-environment-inspector.scss',
})
export class SceneEnvironmentInspector {
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    private readonly fogMode = viewChild<ElementRef<HTMLSelectElement>>('fogMode');
    private readonly scope = computed(() => ({
        generation: this.editor.workspaceGeneration(),
        scene: this.editor.snapshot()?.active_scene_id ?? null,
    }), {equal: (a, b) => a.generation === b.generation && a.scene === b.scene});
    private readonly sceneEnvironment = computed(() => {
        const source = this.editor.snapshot()?.document.environment;
        return {
            scope: this.scope(),
            ambient: source?.ambient_linear ?? DEFAULT_AMBIENT,
            exposure: source?.sky_exposure_ev ?? 0,
        };
    }, {
        equal: (a, b) => a.scope === b.scope &&
        a.exposure === b.exposure && a.ambient.every((channel, index) => channel === b.ambient[index])});
    private readonly draft = linkedSignal(() => {
        const current = this.sceneEnvironment();
        return {ambient: skyColorDraft(current.ambient), exposure: String(current.exposure)};
    });
    private readonly sceneFog = computed(() => ({
        scope: this.scope(),
        value: this.editor.snapshot()?.document.environment?.fog ?? null,
    }), {equal: (a, b) => a.scope === b.scope && equalFog(a.value, b.value)});
    private readonly fogDraft = linkedSignal(() => {
        const fog = this.sceneFog().value;
        const source = fog ?? DEFAULT_FOG;
        return {
            enabled: fog !== null,
            color: skyColorDraft(source.color_linear),
            density: String(source.density),
            baseHeight: String(source.base_height),
            heightFalloff: String(source.height_falloff),
            startDistance: String(source.start_distance ?? 0),
        };
    });
    protected readonly fields = form(this.draft);
    protected readonly fogFields = form(this.fogDraft);
    protected readonly fogSupported = computed(() =>
        this.editor.capabilities()?.commands?.some(command => command.name === 'set_scene_fog') ?? false);
    protected readonly volumetricFogSupported = computed(() =>
        this.editor.capabilities()?.commands?.some(command => command.name === VOLUMETRIC_FOG_COMMAND) === true);
    private readonly sceneVolumetricFog = computed(() => ({
        scope: this.scope(),
        value: this.editor.snapshot()?.document.environment?.volumetric_fog ?? null,
    }), {equal: (a, b) => a.scope === b.scope && equalVolumetricFog(a.value, b.value)});
    private readonly volumetricDraft = linkedSignal(() => volumetricFogDraft(this.sceneVolumetricFog().value));
    protected readonly volumetricFields = form(this.volumetricDraft);
    protected readonly clearingVolumetricFog = computed(() => this.volumetricFogSupported() &&
        this.volumetricDraft().mode === 'analytic' && this.sceneVolumetricFog().value !== null);
    protected readonly hdrExposure = computed(() => {
        const mode = this.editor.snapshot()?.document.environment?.lighting?.exposure.mode;
        return mode === 'manual' || mode === 'adaptive';
    });
    protected readonly postProcessSupported = computed(() =>
        this.editor.capabilities()?.commands?.some(command => command.name === POST_PROCESS_COMMAND) === true);
    private readonly scenePostProcess = computed(() => ({
        scope: this.scope(),
        value: this.editor.snapshot()?.document.environment?.post_process ?? null,
    }), {equal: (a, b) => a.scope === b.scope && equalPostProcess(a.value, b.value)});
    private readonly grading = linkedSignal(() => postProcessDraft(this.scenePostProcess().value));
    protected readonly gradingFields = form(this.grading);
    protected readonly gradingControls = POST_PROCESS_FIELDS;
    protected readonly gradingCandidate = computed(() => postProcessCandidate(this.grading()));
    protected readonly canApplyPostProcess = computed(() => {
        const {value, error} = this.gradingCandidate();
        return this.editable() && this.postProcessSupported() && this.hdrExposure() && !this.busy() &&
            error === null && !equalPostProcess(this.scenePostProcess().value, value);
    });
    protected readonly volumetricExposureHint = computed(() => {
        if (this.hdrExposure() || this.volumetricDraft().mode !== 'volumetric') return null;
        return this.sceneVolumetricFog().value
            ? 'Legacy exposure uses analytic fog. Apply Manual or Adaptive exposure in Scene Lighting to restore volumetric fog.'
            : 'Apply Manual or Adaptive exposure in Scene Lighting before enabling volumetric fog.';
    });
    protected readonly volumetricCandidate = computed((): {value: VolumetricFog | null; error: string | null} => {
        try {
            return {value: volumetricFogFromDraft(this.volumetricDraft()), error: null};
        } catch (error) {
            return {value: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly canApplyVolumetricFog = computed(() => {
        const {value, error} = this.volumetricCandidate();
        return this.editable() && this.volumetricFogSupported() && !this.busy() && error === null &&
            (value === null || this.hdrExposure()) && !equalVolumetricFog(value, this.sceneVolumetricFog().value);
    });
    protected readonly lightingSupported = computed(() =>
        this.editor.capabilities()?.commands?.some(command => command.name === SCENE_LIGHTING_COMMAND) === true);
    protected readonly probeBakingSupported = computed(() =>
        this.lightingSupported() && this.editor.capabilities()?.probe_grid_baking === true);
    private readonly sceneLighting = computed(() => ({
        scope: this.scope(),
        value: this.editor.snapshot()?.document.environment?.lighting ?? null,
    }), {equal: (a, b) => a.scope === b.scope && equalLighting(a.value, b.value)});
    private readonly lightingDraft = linkedSignal(() => {
        const value = this.sceneLighting().value;
        return {localShadow: value?.local_shadow_light ?? '', probeGrid: value?.probe_grid ?? '', exposure: exposureDraft(value?.exposure)};
    });
    protected readonly lightingFields = form(this.lightingDraft);
    private readonly recentProbe = linkedSignal({source: this.scope, computation: (): ProbeGridBakeResult | null => null});
    protected readonly probeGridOptions = computed(() => {
        const options: SearchPickerOption[] = this.editor.catalogueFiles().flatMap(asset => {
            if (asset.kind !== 'probe_grid' || !validCatalogAssetId(asset.asset_id)) return [];
            const generated = /^probes-[\da-f-]{36}(\.probe-grid)?$/i.test(asset.name);
            return [{
                id: asset.asset_id,
                label: generated ? 'Probe grid · ' + asset.name.slice(7, 15) : asset.name,
                keywords: asset.path,
                detailTitle: asset.path,
            }];
        });
        const recent = this.recentProbe();
        if (recent && !options.some(option => option.id === recent.asset_id)) {
            options.unshift({id: recent.asset_id, label: 'Newly baked probe grid', description: `${recent.samples} probes`});
        }
        return options;
    });
    protected readonly localShadowOptions = computed(() => {
        const lights = this.editor.snapshot()?.document.lights ?? [];
        return lights.filter(canCastLocalShadow)
            .map(light => ({id: light.key, label: light.name, description: `${LIGHT_KIND_LABELS[light.kind]} Light`, detailTitle: light.key}));
    });
    protected readonly lightingCandidate = computed((): {value: SceneLighting | null; error: string | null} => {
        try {
            const draft = this.lightingDraft();
            if (draft.localShadow && !this.localShadowOptions().some(light => light.id === draft.localShadow)) {
                throw new Error('Choose an enabled Point or Spot Light to cast local shadows.');
            }
            const exposure = exposureValues(draft.exposure);
            if (exposure.mode === 'legacy' && postProcessActive(this.scenePostProcess().value)) {
                throw new Error('Reset Post-processing and apply it before switching to Legacy exposure.');
            }
            const probe = draft.probeGrid;
            return {value: draft.localShadow || probe || exposure.mode !== 'legacy' ? {
                ...(draft.localShadow ? {local_shadow_light: draft.localShadow} : {}),
                ...(probe ? {probe_grid: probe} : {}),
                exposure,
            } : null, error: null};
        } catch (error) {
            return {value: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly canApplyLighting = computed(() => {
        const candidate = this.lightingCandidate();
        return this.editable() && this.lightingSupported() && !this.busy() && candidate.error === null &&
            !equalLighting(candidate.value, this.sceneLighting().value);
    });
    protected readonly busy = signal(false);
    protected readonly error = linkedSignal({
        source: this.scope, computation: (): string | null => null,
    });
    protected readonly candidate = computed(() => {
        try {
            const draft = this.draft();
            const ambient = skyColorFromDraft(draft.ambient, 'Ambient light');
            const exposure = parseF32(draft.exposure);
            if (exposure === null || Math.abs(exposure) > SKY_EXPOSURE_LIMIT) {
                throw new Error(`Sky exposure must be between −${SKY_EXPOSURE_LIMIT} and ${SKY_EXPOSURE_LIMIT} EV.`);
            }
            return {value: {ambient, exposure}, error: null};
        } catch (error) {
            return {value: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly fogCandidate = computed((): { value: SceneFog | null; error: string | null } => {
        const draft = this.fogDraft();
        if (!draft.enabled) return {value: null, error: null};
        try {
            return {
                value: {
                    color_linear: skyColorFromDraft(draft.color, 'Fog color'),
                    density: fogNumber(draft.density, 'Fog density', 0, 1),
                    base_height: fogNumber(draft.baseHeight, 'Fog base height'),
                    height_falloff: fogNumber(draft.heightFalloff, 'Fog height falloff', 0, 1),
                    start_distance: fogNumber(draft.startDistance, 'Fog start distance', 0),
                }, error: null
            };
        } catch (error) {
            return {value: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly canApply = computed(() => {
        const value = this.candidate().value;
        const current = this.sceneEnvironment();
        return this.editable() && !this.busy() && !!value &&
            (current.exposure !== value.exposure ||
                value.ambient.some((channel, index) => channel !== current.ambient[index]));
    });

    protected readonly canApplyFog = computed(() => {
        const candidate = this.fogCandidate();
        return this.editable() && this.fogSupported() && !this.busy() && candidate.error === null &&
            !equalFog(this.sceneFog().value, candidate.value);
    });

    constructor() {
        effect(() => {
            if (!this.probeBakingSupported() || this.scope().scene === null) return;
            untracked(() => void this.editor.assets().catch(() => undefined));
        });
    }

    protected async apply(): Promise<void> {
        const value = this.candidate().value;
        const context = this.sceneEnvironment();
        if (!value || !this.canApply()) return;
        await this.commit({
            type: 'set_scene_environment', ambient_linear: value.ambient, sky_exposure_ev: value.exposure,
        }, () => this.sceneEnvironment() === context);
    }

    protected async applyFog(): Promise<void> {
        if (!this.canApplyFog()) return;
        const context = this.sceneFog();
        await this.commit({type: 'set_scene_fog', fog: this.fogCandidate().value}, () => this.sceneFog() === context);
    }

    protected async applyVolumetricFog(): Promise<void> {
        if (!this.canApplyVolumetricFog()) return;
        const context = this.sceneVolumetricFog();
        const sceneRevision = this.editor.snapshot()?.scene_revision;
        const fog = this.volumetricCandidate().value;
        await this.commit({type: VOLUMETRIC_FOG_COMMAND, fog},
            () => this.sceneVolumetricFog() === context, sceneRevision);
        if (fog === null && !this.destroy.destroyed && this.scope() === context.scope && this.sceneVolumetricFog().value === null) {
            this.fogMode()?.nativeElement.focus({preventScroll: true});
        }
    }

    protected chooseLocalShadow(id: string): void {
        if (!this.editable() || this.busy() || (id && !this.localShadowOptions().some(light => light.id === id))) return;
        this.lightingFields.localShadow().value.set(id);
    }

    protected chooseProbeGrid(id: string): void {
        if (!this.editable() || this.busy() || (id && !this.probeGridOptions().some(option => option.id === id))) return;
        this.lightingFields.probeGrid().value.set(id);
    }

    protected selectBakedGrid(result: ProbeGridBakeResult): void {
        this.recentProbe.set(result);
        this.lightingFields.probeGrid().value.set(result.asset_id);
        void this.editor.assets().catch(() => undefined);
    }

    protected resetPostProcess(): void {
        if (!this.editable() || !this.hdrExposure() || this.busy()) return;
        this.grading.set(postProcessDraft(null));
        this.error.set(null);
    }

    protected async applyPostProcess(): Promise<void> {
        if (!this.canApplyPostProcess()) return;
        const context = this.scenePostProcess();
        const sceneRevision = this.editor.snapshot()?.scene_revision;
        await this.commit({type: POST_PROCESS_COMMAND, post_process: this.gradingCandidate().value},
            () => this.scenePostProcess() === context && this.hdrExposure(), sceneRevision);
    }

    protected async applyLighting(): Promise<void> {
        if (!this.canApplyLighting()) return;
        const context = this.sceneLighting();
        const sceneRevision = this.editor.snapshot()?.scene_revision;
        await this.commit({type: SCENE_LIGHTING_COMMAND, lighting: this.lightingCandidate().value},
            () => this.sceneLighting() === context, sceneRevision);
    }

    private async commit(command: EditorCommand, ownsDraft: () => boolean, sceneRevision?: number): Promise<void> {
        const scope = this.scope();
        if (scope.scene === null) return;
        const owns = () => !this.destroy.destroyed && ownsDraft();
        this.busy.set(true);
        this.error.set(null);
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            if (!owns() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (sceneRevision !== undefined && sceneRevision !== snapshot.scene_revision) {
                throw new Error('The scene changed. Review the settings before applying them again.');
            }
            await this.editor.execute(command, scope.generation, snapshot.revision);
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && owns()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else {
                await commit();
            }
        } catch (error) {
            if (owns()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (!this.destroy.destroyed) this.busy.set(false);
        }
    }
}

function equalLighting(left: SceneLighting | null, right: SceneLighting | null): boolean {
    if ((left?.local_shadow_light ?? null) !== (right?.local_shadow_light ?? null) ||
        (left?.probe_grid ?? null) !== (right?.probe_grid ?? null)) return false;
    return equalExposure(left?.exposure ?? {mode: 'legacy'}, right?.exposure ?? {mode: 'legacy'});
}

function equalExposure(left: SceneExposure, right: SceneExposure): boolean {
    if (left.mode === 'legacy' || right.mode === 'legacy') return left.mode === right.mode;
    if (left.compensation_ev !== right.compensation_ev) return false;
    if (left.mode === 'manual' || right.mode === 'manual') return left.mode === right.mode;
    return left.min_ev === right.min_ev && left.max_ev === right.max_ev &&
        left.brighten_seconds === right.brighten_seconds && left.darken_seconds === right.darken_seconds;
}

function equalFog(left: SceneFog | null, right: SceneFog | null): boolean {
    if (left === null || right === null) return left === right;
    return left.density === right.density && left.height_falloff === right.height_falloff &&
        left.base_height === right.base_height && (left.start_distance ?? 0) === (right.start_distance ?? 0) &&
        left.color_linear.every((channel, index) => channel === right.color_linear[index]);
}

function equalVolumetricFog(left: VolumetricFog | null, right: VolumetricFog | null): boolean {
    if (left === null || right === null) return left === right;
    return left.quality === right.quality && left.density === right.density && left.height_falloff === right.height_falloff &&
        left.base_height === right.base_height && left.start_distance === right.start_distance &&
        left.end_distance === right.end_distance && left.scattering_intensity === right.scattering_intensity &&
        left.phase_anisotropy === right.phase_anisotropy && left.tint_linear.every((channel, index) => channel === right.tint_linear[index]);
}

function fogNumber(draft: string, label: string, min = -Infinity, max = Infinity): number {
    const value = parseF32(draft);
    if (value === null || value < min || value > max) {
        if (max === 1) throw new Error(`${label} must be between 0 and 1.`);
        if (min === 0) throw new Error(`${label} must be a finite number of at least zero.`);
        throw new Error(`${label} must be a finite number.`);
    }
    return value;
}
