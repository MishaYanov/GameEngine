import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import type {SceneEntity, SceneId} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {
    type EnvironmentMember, type EnvironmentProfile, MAX_ENVIRONMENT_KEYS, MAX_ENVIRONMENT_PROFILES,
    validEnvironmentLibrary,
} from '../../../../core/editor/environment-profiles.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {SceneEditingService} from '../scene-editing.service';
import {
    environmentFromDraft, environmentProfileDraft, environmentScalars, environmentTick, environmentVectors, newEnvironmentDraft,
} from './environment-profile-draft';

const noProfiles: readonly EnvironmentProfile[] = [];

@Component({
    selector: 'editor-environment-profiles',
    imports: [DecimalField, DecimalValidation, FormField, EditorSearchPicker],
    templateUrl: './environment-profiles.html',
    styleUrl: './environment-profiles.scss',
})
export class EnvironmentProfiles {
    readonly editable = input(false);
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly baseline = computed(() => {
        const snapshot = this.editor.snapshot();
        const profiles = snapshot?.project.environment?.profiles ?? noProfiles;
        return {generation: this.editor.workspaceGeneration(), scene: snapshot?.active_scene_id ?? null,
            profiles, signature: JSON.stringify(profiles)};
    }, {equal: (a, b) => a.generation === b.generation && a.scene === b.scene && a.signature === b.signature});

    protected readonly profiles = computed(() => this.baseline().profiles);
    private readonly selection = linkedSignal({source: this.baseline, computation: (source, previous): string | null => {
        const prior = source.generation === previous?.source.generation && source.scene === previous.source.scene
            ? previous.value : null;
        return source.profiles.find(profile => profile.id === prior)?.id ??
            source.profiles.find(profile => profile.members.some(member => member.scene_id === source.scene))?.id ??
            source.profiles[0]?.id ?? null;
    }});
    protected readonly saved = computed(() => this.profiles().find(profile => profile.id === this.selection()) ?? null);
    private readonly initial = computed(() => {
        const baseline = this.baseline();
        const profile = this.saved();
        if (profile) return {baseline, value: environmentProfileDraft(profile)};
        const catalog = this.editor.snapshot()?.project;
        const active = baseline.scene;
        const scene = this.memberChoices().find(choice => choice.id === active)?.id ?? null;
        let suffix = 1;
        while (this.profiles().some(item => item.id === `environment-${suffix}`)) suffix++;
        return {baseline, value: newEnvironmentDraft(`environment-${suffix}`, scene, catalog?.fixed_hz ?? 60)};
    }, {equal: (a, b) => a.baseline === b.baseline && JSON.stringify(a.value) === JSON.stringify(b.value)});
    private readonly draft = linkedSignal(() => structuredClone(this.initial().value));
    protected readonly fields = form(this.draft);
    protected readonly keyIndex = linkedSignal({source: this.initial, computation: () => 0});
    protected readonly members = computed(() => this.draft().members);
    protected readonly keyframes = computed(() => this.draft().keyframes);
    protected readonly removing = linkedSignal({source: this.initial, computation: () => false});
    protected readonly pending = signal(false);
    protected readonly error = linkedSignal({source: this.baseline, computation: (): string | null => null});
    protected readonly status = linkedSignal({source: this.baseline, computation: (): string | null => null});
    protected readonly changed = computed(() => this.removing() || JSON.stringify(this.draft()) !== JSON.stringify(this.initial().value));
    protected readonly reachedProfileLimit = computed(() => this.profiles().length >= MAX_ENVIRONMENT_PROFILES);
    protected readonly available = computed(() => this.editable() && !this.pending());
    protected readonly vectors = environmentVectors;
    protected readonly scalars = environmentScalars;
    protected readonly axes = [{key: 'x', label: 'X', channel: 'Red'}, {key: 'y', label: 'Y', channel: 'Green'},
        {key: 'z', label: 'Z', channel: 'Blue'}] as const;

    protected readonly memberChoices = computed(() => {
        const project = this.editor.snapshot()?.project;
        const id = this.selection();
        const occupied = new Set(this.profiles().filter(profile => profile.id !== id).flatMap(profile => profile.members.map(member => member.scene_id)));
        const cells = new Set(project?.world_regions?.map(region => region.scene));
        return (project?.scenes ?? []).filter(scene => !occupied.has(scene.id) && !cells.has(scene.id))
            .map(scene => ({id: scene.id, label: scene.id, description: scene.asset_path}));
    });
    protected readonly addMemberOptions = computed(() => this.memberChoices().filter(option =>
        !this.members().some(member => member.scene_id === option.id)));
    protected readonly liveScene = computed(() => this.baseline().scene);
    protected readonly suns = computed(() => (this.editor.snapshot()?.document.lights ?? []).filter(light => light.kind === 'directional')
        .map(light => ({id: light.key, label: light.name, description: light.key})));
    protected readonly emitters = computed(() => {
        const entities = this.editor.snapshot()?.document.entities ?? [];
        const byKey = new Map(entities.map(entity => [entity.key, entity]));
        return entities.filter(entity => entity.particle_emitter?.enabled && activeHierarchy(entity, byKey))
            .map(entity => ({id: entity.key, label: entity.name, description: entity.key}));
    });
    private readonly sequenceOptions = computed(() => {
        const byScene = new Map<SceneId, {id: string; label: string; description: string}[]>();
        for (const instance of this.editor.snapshot()?.project.sequences?.instances ?? []) {
            const option = {id: instance.id, label: instance.id, description: instance.sequence_id};
            const scene = byScene.get(instance.scene_id);
            if (scene) scene.push(option);
            else byScene.set(instance.scene_id, [option]);
        }
        return byScene;
    });
    protected readonly memberRows = computed(() => this.members().map(member =>
        ({member, sequences: this.sequenceOptions().get(member.scene_id) ?? []})));
    protected readonly slots = computed(() => [...new Set(this.keyframes().map(frame => frame.cueSlot.trim()).filter(Boolean))]);
    protected readonly nextKey = computed(() => {
        const frames = this.keyframes();
        if (frames.length >= MAX_ENVIRONMENT_KEYS) return null;
        const duration = environmentTick(this.draft().duration);
        if (duration === null || duration === 0) return null;
        const ticks = frames.map(key => environmentTick(key.tick, duration - 1));
        if (ticks.some((tick, index) => tick === null || (index > 0 && tick <= (ticks[index - 1] ?? Infinity)))) return null;
        const gap = (index: number) => {
            const start = ticks[index - 1] ?? -1;
            const end = ticks[index] ?? duration;
            return end - start > 1 ? {index, tick: Math.floor((start + end) / 2)} : null;
        };
        return gap(this.keyIndex() + 1) ??
            Array.from({length: frames.length + 1}, (_, index) => gap(index)).find(value => value !== null) ?? null;
    });

    protected readonly candidate = computed((): {profiles: readonly EnvironmentProfile[] | null; error: string | null} => {
        const project = this.editor.snapshot()?.project;
        if (!project) return {profiles: null, error: null};
        try {
            const saved = this.saved();
            const current = this.profiles();
            const profile = this.removing() ? null : environmentFromDraft(this.draft());
            const profiles = saved ? current.flatMap(item => item.id === saved.id ? (profile ? [profile] : []) : [item]) :
                profile ? [...current, profile] : current;
            if (!validEnvironmentLibrary({profiles}, new Set(project.scenes.map(scene => scene.id)), project.sequences?.instances ?? [])) {
                throw new Error('Choose unique profile and scene IDs and bind each cue to a sequence instance in its member scene.');
            }
            if (profile) this.validateActiveMember(profile);
            return {profiles, error: null};
        } catch (error) {
            return {profiles: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly canApply = computed(() => this.available() && (!this.saved() || this.changed()) && this.candidate().profiles !== null);

    protected chooseProfile(id: string): void {
        if (this.available() && !this.changed() && this.profiles().some(profile => profile.id === id)) this.selection.set(id);
    }

    protected addProfile(): void {
        if (this.available() && !this.changed() && !this.reachedProfileLimit()) this.selection.set(null);
    }

    protected discard(): void {
        this.draft.set(structuredClone(this.initial().value));
        this.keyIndex.set(0);
        this.removing.set(false);
        this.error.set(null);
    }

    protected addMember(id: SceneId): void {
        if (this.available() && this.addMemberOptions().some(option => option.id === id)) {
            this.draft.update(draft => ({...draft, members: [...draft.members, {scene_id: id}]}));
        }
    }

    protected removeMember(id: SceneId): void {
        if (this.available()) this.draft.update(draft => ({...draft, members: draft.members.filter(member => member.scene_id !== id)}));
    }

    protected bind(scene: SceneId, key: 'sun' | 'precipitation', id: string): void {
        if (this.available() && scene === this.liveScene() && (!id || (key === 'sun' ? this.suns() : this.emitters()).some(option => option.id === id))) {
            this.updateMember(scene, member => ({...member, [key]: id || null}));
        }
    }

    protected bindCue(scene: SceneId, slot: string, id: string): void {
        if (!this.available() || !this.slots().includes(slot) || (id && !this.sequenceOptions().get(scene)?.some(option => option.id === id))) return;
        this.updateMember(scene, member => ({...member, cue_bindings: Object.fromEntries([
            ...Object.entries(member.cue_bindings ?? {}).filter(([name]) => name !== slot), ...(id ? [[slot, id]] : []),
        ])}));
    }

    protected addKey(): void {
        const position = this.nextKey();
        const selected = this.keyframes()[this.keyIndex()];
        if (!selected || !position || !this.available()) return;
        const {index, tick} = position;
        const key = {...structuredClone(selected), tick: String(tick), cueSlot: ''};
        this.draft.update(draft => ({...draft, keyframes: [...draft.keyframes.slice(0, index), key, ...draft.keyframes.slice(index)]}));
        this.keyIndex.set(index);
    }

    protected removeKey(): void {
        if (!this.available() || this.keyframes().length <= 1) return;
        const index = this.keyIndex();
        this.draft.update(draft => ({...draft, keyframes: draft.keyframes.filter((_, row) => row !== index)}));
        this.keyIndex.set(Math.min(index, this.keyframes().length - 1));
    }

    protected async apply(): Promise<void> {
        const profiles = this.candidate().profiles;
        if (!profiles || !this.canApply()) return;
        const base = this.baseline();
        const id = this.removing() ? null : this.draft().id;
        this.pending.set(true);
        this.status.set(null);
        this.error.set(null);
        const sameScene = () => !this.lifetime.destroyed && this.baseline().generation === base.generation && this.baseline().scene === base.scene;
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            if (!sameScene() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (this.baseline().signature !== base.signature || this.candidate().error) {
                throw new Error('The environment library or scene bindings changed. Review the profile before applying it.');
            }
            await this.editor.execute({type: 'set_project', project: {...snapshot.project, environment: {profiles}}}, base.generation, snapshot.revision);
            if (sameScene()) {
                if (id) this.selection.set(id);
                this.status.set(id ? 'Environment profile applied.' : 'Environment profile removed.');
            }
        };
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && sameScene()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await commit();
        } catch (error) {
            if (sameScene()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (!this.lifetime.destroyed) this.pending.set(false);
        }
    }

    private updateMember(scene: SceneId, update: (member: EnvironmentMember) => EnvironmentMember): void {
        this.draft.update(draft => ({...draft, members: draft.members.map(member => member.scene_id === scene ? update(member) : member)}));
    }

    private validateActiveMember(profile: EnvironmentProfile): void {
        const member = profile.members.find(item => item.scene_id === this.liveScene());
        if (member?.sun && !this.suns().some(option => option.id === member.sun)) throw new Error('Choose an active directional sun in this scene.');
        if (member?.precipitation && !this.emitters().some(option => option.id === member.precipitation)) {
            throw new Error('Choose an active precipitation emitter in this scene.');
        }
    }
}

function activeHierarchy(entity: SceneEntity, byKey: ReadonlyMap<string, SceneEntity>): boolean {
    let current: SceneEntity | undefined = entity;
    for (let depth = 0; current && depth < byKey.size; depth++) {
        if (current.active === false) return false;
        if (current.parent == null) return true;
        current = byKey.get(current.parent);
    }
    return false;
}
