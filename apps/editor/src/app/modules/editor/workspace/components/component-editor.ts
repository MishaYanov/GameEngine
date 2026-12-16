import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {ComponentProperty} from './component-property';
import {InspectorClipboard} from './inspector-clipboard';
import {
    addComponentCatalog,
    type AddComponentChoice,
    type SpecialistAttachment,
    type SpecialistAttachmentChoice
} from './add-component-catalog';
import {
    afterNextRender,
    Component,
    computed,
    effect,
    ElementRef,
    inject,
    Injector,
    input,
    model,
    output,
    signal,
    untracked,
    viewChild,
} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {matchesComponentProperty} from './component-property-search';
import {
    type ComponentData, type ComponentRecord, type ComponentTypeDescriptor, isSurfaceComponent, validCatalogAssetId,
} from '../../../../core/editor/editor-components';
import type {Collider, ModelAsset} from '../../../../core/editor/editor.models';
import {ColliderInspector} from '../collider/collider-inspector';
import {ParticleInspectorPreview} from '../particle-designer/particle-inspector-preview';
import {ParticleCollisionFields} from '../particle-designer/particle-collision-fields';
import {
    changeColliderInteraction,
    type ColliderInteractionChange,
    type ColliderKind,
    defaultCollider,
    replaceColliderShape,
} from '../collider/collider';
import {acceptsSaturation, componentDraft, componentFromDraft, type ComponentTarget, selectedModelAsset} from './component-draft';
import type {ScriptDescriptor, ScriptField, ScriptReferenceField} from '../../../../core/editor/object-scripts.models';
import {scriptDraft, servesScriptReference} from './script-component-draft';
import {MachineEditor} from './machine-editor';
import {CONTROLLER_FIELDS} from '../../../../core/editor/character-controller.models';
import type {MachineDefinition} from '../../../../core/editor/state-machine.models';
import type {AnimationSettings} from '../../../../core/editor/animation.models';
import {AnimationEditor} from './animation-editor';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {sceneReferenceOptions} from '../scene-reference-options';
import {CameraRigFields} from '../game-settings/camera-rig-fields';
import {skyColorChannels} from './sky-component-draft';
import {SkyPanoramaPicker} from './sky-panorama-picker';
import {particlePresetLabel} from '../particle-designer/particle-designer.models';
import {PARTICLE_NUMBER_FIELDS, particleSpaceHint} from '../../../../core/editor/particle-emitter.models';
import {EditorParticleSpritePicker} from '../particle-designer/particle-sprite-picker';
import {EditorService} from '../../../../core/editor/editor.service';
import {PHYSICS_LAYER_COUNT} from '../../../../core/editor/physics-layers.models';
import {validateCameraLens} from './camera-component-draft';
import type {InputActionsAsset} from '../../../../core/game-input/input-actions.models';
import type {InputActionsRef} from '../../../../core/editor/player-controller.models';
import {AudioSourceInspector} from '../audio-source/audio-source-inspector';
import {SCENE_ACOUSTICS_COMMAND} from '../../../../core/editor/scene-acoustics.models';
import {
    type AudioAuditionScope,
    audioGameplaySignals,
    legacyCombatCues
} from '../../../../core/editor/audio-source.models';
import {AudioMarkerFields} from '../audio-source/audio-marker-fields';
import {audioClipDragType, readAudioClipDrag} from '../audio-source/audio-clip-drag';
import {PbrMaterialFields} from './pbr-material-fields';
import {MaterialBindingFields} from '../materials/material-binding-fields';
import type {BindingDraft} from '../materials/material-draft';
import {LIGHT_KIND_LABELS, SCENE_LIGHTING_COMMAND} from '../../../../core/editor/lighting.models';

export type ComponentEditIntent =
	| { readonly kind: 'add'; readonly component: ComponentRecord; readonly expected: string | null }
	| {
			readonly kind: 'replace';
			readonly component: ComponentRecord;
			readonly expected: string | null;
	  }
	| { readonly kind: 'remove'; readonly component_id: string; readonly expected: string }
	| { readonly kind: 'enabled'; readonly component_id: string; readonly enabled: boolean; readonly expected?: string };

let nextComponentEditorId = 0;

@Component({
	selector: 'editor-component-editor',
    imports: [DecimalField, DecimalValidation, FormField, ColliderInspector, MachineEditor, AnimationEditor, EditorSearchPicker, CameraRigFields,
        AudioSourceInspector, AudioMarkerFields, SkyPanoramaPicker, EditorParticleSpritePicker, ParticleCollisionFields, ParticleInspectorPreview,
        PbrMaterialFields, MaterialBindingFields, EditorIcon, ComponentProperty],
	templateUrl: './component-editor.html',
	styleUrls: ['./component-editor.scss', './component-editor-theme.scss'],
})
export class ComponentEditor {
    protected readonly colliderLabels = {
        box: 'Box shape', oriented_box: 'Oriented box', sphere: 'Sphere shape',
        compound: 'Compound shape',
        convex_hull: 'Convex hull', static_tri_mesh: 'Static triangle mesh',
        heightfield: 'Terrain heightfield', particle_surface: 'Particle collision surface',
    } satisfies Record<Collider['kind'], string>;
	readonly components = input<readonly ComponentRecord[]>([]);
    readonly componentOrigins = input<ReadonlyMap<string, string>>();
    readonly query = input('');
    readonly favoriteKinds = model<readonly string[]>([]);
    protected readonly collapsed = signal<ReadonlySet<string>>(new Set());
    protected readonly orderedComponents = computed(() => {
        const favorites = this.favoriteKinds();
        const query = this.query();
        return this.components()
            .filter(component => !query || matchesComponentProperty(component, this.label(component), query))
            .sort((a, b) => Number(favorites.includes(b.data.kind)) - Number(favorites.includes(a.data.kind)) ||
                a.data.kind.localeCompare(b.data.kind) || a.id.localeCompare(b.id));
    });

    protected favorite(kind: string): void {
        this.favoriteKinds.update(kinds => kinds.includes(kind)
            ? kinds.filter(current => current !== kind) : [...kinds, kind]);
    }

    protected fold(id: string): void {
        if (this.collapsed().has(id)) this.expand(id);
        else this.collapsed.update(hidden => new Set([...hidden, id]));
    }

    expand(id: string): void {
        this.collapsed.update(hidden => new Set([...hidden].filter(current => current !== id)));
    }
	readonly types = input<readonly ComponentTypeDescriptor[]>([]);
    readonly attachmentCount = input<number | null>(null);
    readonly specialistAttachments = input<readonly SpecialistAttachmentChoice[]>([]);
    readonly specialistAttachmentRequested = output<SpecialistAttachment>();
	readonly scriptTypes = input<readonly ScriptDescriptor[]>([]);
	readonly scriptSlots = input<readonly string[]>([]);
    readonly scriptBindings = input<Readonly<Record<string, string>>>({});
	readonly entities = input<readonly ComponentTarget[]>([]);
	protected readonly machineTargets = computed(() => {
		const targets = this.entities();
		const snapshot = this.editor?.snapshot?.();
		// A Prop or prefab may reuse a key from the active scene.
		if (!snapshot || targets !== snapshot.document?.entities) return targets;
		const bodies = snapshot.project.rigid_body_scenes?.find(scene => scene.scene_id === snapshot.active_scene_id)?.bodies;
		if (!bodies?.length) return targets;
		const bound = new Set(bodies.map(body => body.entity));
		return targets.map(target => bound.has(target.key) ? {...target, boundRigidBody: true} : target);
	});
	readonly models = input<readonly ModelAsset[]>([]);
    readonly gameActions = input<readonly string[]>([]);
    readonly interactablePinned = input(false);
    readonly playerBodyIssue = input<string | null>(null);
    readonly inputActionAssets = input<readonly InputActionsAsset[]>([]);
    readonly inputActionAssetsEnabled = input(false);
    readonly skyPanoramaAssetsEnabled = input(false);
    readonly focusedComponent = input<ComponentRecord | null>(null);
    readonly behaviorWorkspaceAvailable = input(false);
    readonly behaviorWorkspaceRequested = output<string>();
    readonly audioWorkspaceAvailable = input(false);
    readonly audioWorkspaceRequested = output<string>();
    readonly animationWorkspaceAvailable = input(false);
    readonly animationWorkspaceRequested = output<string>();
    readonly particleDesignerAvailable = input(false);
    readonly particleDesignerRequested = output<string>();
    protected readonly particlePresetLabel = particlePresetLabel;
	readonly ownerKey = input('');
    readonly terrainMeshKey = input('');
    readonly initialCollider = input<Collider | null>(null);
	readonly contextKey = input('');
	readonly editable = input(false);
	readonly pending = input(false);
	readonly error = input<string | null>(null);
	readonly acknowledged = input(0);
	readonly previewAllowed = input(false);
    readonly audioScope = input<AudioAuditionScope | null>(null);
    readonly assetGeneration = input<number | null>(null);
	readonly actionRequested = output<ComponentEditIntent>();
	readonly draftOpenChanged = output<boolean>();
    private readonly editor = inject(EditorService, {optional: true});
    private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
    private readonly injector = inject(Injector);
    protected readonly clipboard = inject(InspectorClipboard);
    protected readonly defaults = computed(() => componentDraft(this.draftKind(), '', this.ownerKey()));
    private readonly draftKind = computed(() => this.draft().kind);
    protected readonly adding = signal(false);
    protected readonly clipboardMessage = signal('');
    private readonly heading = viewChild<ElementRef<HTMLElement>>('componentHeading');
    private readonly draftForm = viewChild<ElementRef<HTMLElement>>('draftForm');
    private draftTrigger: { readonly button: HTMLButtonElement | null; readonly context: string } | null = null;
    private draftScope: { readonly context: string; readonly acknowledged: number } | null = null;
	protected readonly open = signal(false);
	protected readonly selectedKind = signal<AddComponentChoice['id']>('native_behavior');
	protected readonly draft = signal(componentDraft('native_behavior', '', ''));
    private readonly draftBaseline = signal('');
	protected readonly fields = form(this.draft);
	protected readonly collider = signal<Collider>(defaultCollider('box')!);
	protected readonly colliderInvalid = signal(false);
	protected readonly animationPending = signal(false);
	protected readonly hasAnimator = computed(() => {
		const owner = this.entities().find(entity => entity.key === this.ownerKey());
		return !!owner?.animator || (owner?.component_views ?? owner?.components ?? this.components())
			.some(component => component.data.kind === 'animator');
	});
	protected readonly original = signal<ComponentRecord | undefined>(undefined);
    protected readonly draftTitle = computed(() => {
        const original = this.original();
        return original ? 'Edit ' + this.label(original) : 'Add ' + this.typeLabel(this.draft().kind);
    });
	protected readonly axes = ['x', 'y', 'z'] as const;
	protected readonly colors = ['r', 'g', 'b', 'a'] as const;
	protected readonly meshSourceGraph = computed(() => {
		const material = this.original()?.data;
		return material?.kind === 'mesh_renderer' ? material.material?.source_graph : undefined;
	});
    protected readonly pbrMaterialsAvailable = computed(() => this.editor?.capabilities?.()?.pbr_materials === true);
    protected readonly materialAssetsAvailable = computed(() => this.editor?.capabilities?.()?.material_assets === true);
    private readonly materialFields = viewChild(MaterialBindingFields);
    protected readonly saturationAvailable = computed(() =>
        acceptsSaturation(this.entities().find(entity => entity.key === this.ownerKey()), this.components()));
    protected readonly fixedHz = computed(() => this.editor?.snapshot?.()?.project?.fixed_hz ?? null);
    protected readonly lightKinds = LIGHT_KIND_LABELS;
    protected readonly spotAvailable = computed(() =>
        this.editor?.capabilities?.()?.commands?.some(command => command.name === SCENE_LIGHTING_COMMAND) === true);
    protected readonly weatheringMaskOptions = computed(() => (this.editor?.catalogueFiles?.() ?? []).flatMap(asset =>
        asset.kind === 'texture' && validCatalogAssetId(asset.asset_id) && /\.png$/i.test(asset.path)
            ? [{id: asset.asset_id, label: asset.name, description: asset.path}] : [],
    ));
	protected readonly controllerFields = CONTROLLER_FIELDS;
	protected readonly previewSourceMatches = computed(() => {
		const original = this.original();
		return (
			this.previewAllowed() &&
			original?.data.kind === 'animation' &&
			JSON.stringify(original.data.settings.source) ===
				JSON.stringify(this.draft().animation?.source)
		);
	});
    protected readonly particleFields = PARTICLE_NUMBER_FIELDS;
    protected readonly particleSpaceHint = particleSpaceHint;
    protected readonly particleSpaceHintId = `component-editor-${nextComponentEditorId++}-particle-space-hint`;
    protected readonly particleChannels = [{key: 'r', label: 'Red'}, {key: 'g', label: 'Green'}, {
        key: 'b',
        label: 'Blue'
    }] as const;
    protected readonly audioGameplaySignals = audioGameplaySignals;
    protected readonly legacyCombatCues = legacyCombatCues;
    protected readonly audioOcclusionAvailable = computed(() =>
        this.editor?.capabilities?.()?.commands?.some(command => command.name === SCENE_ACOUSTICS_COMMAND) === true);
    protected chooseAudioEventClip(id: string): void {
        if (this.fields.audioSource.eventClip().value() === id) return;
        this.fields.audioSource.eventClip().value.set(id);
        this.fields.audioSource.eventMarker().value.set('');
    }

    protected readonly audioClips = computed(() => this.models().filter(asset => asset.kind === 'audio_clip' && asset.asset_id));
    protected readonly audioClipOptions = computed(() => this.audioClips().flatMap(clip =>
        clip.asset_id ? [{id: clip.asset_id, label: clip.name, description: clip.path}] : []
    ));
    protected readonly meshModels = computed(() => this.models().filter(asset => !asset.kind || asset.kind === 'model'));
    protected readonly meshModelOptions = computed(() => this.meshModels().map(model => ({
        id: model.path, label: model.name, description: model.path,
    })));
    protected readonly modelMeshOptions = computed(() =>
        selectedModelAsset(this.meshModels(), this.draft().model_path, this.original())?.meshes ?? []);
    protected readonly meshIdentityOptions = computed(() => [
        {id: '', label: 'Use mesh index'},
        ...this.modelMeshOptions().map(mesh => ({id: mesh.id, label: (mesh.name || 'Mesh') + ' (' + mesh.index + ')'})),
    ]);
    protected readonly inputSourceOptions = computed(() => [
        {id: '', label: 'Project Input'},
        ...this.inputActionAssets().map(asset => ({id: asset.id, label: asset.path})),
    ]);
	protected readonly available = computed(() => this.editable() && !this.pending() &&
		!this.components().some(component => isSurfaceComponent(component.data.kind)));
    protected readonly choices = computed(() => addComponentCatalog(
        this.types(), this.components(), kind => this.pinned(kind), this.specialistAttachments(),
        this.attachmentCount() ?? this.components().length,
    ));
    protected readonly selectedChoice = computed(() => this.choices().find(choice => choice.id === this.selectedKind()));
    protected readonly canAdd = computed(() => !!this.selectedChoice() && !this.selectedChoice()?.unavailableReason);
    protected readonly typeOptions = computed(() => this.choices().map(choice => ({
        id: choice.id,
        label: choice.label,
        description: choice.group + ' · ' + (choice.unavailableReason ?? choice.description),
        keywords: choice.keywords,
        disabled: !!choice.unavailableReason,
    })));
    protected readonly entityOptions = computed(() => sceneReferenceOptions(this.entities()));
	protected readonly cameraTargets = computed(() => this.entities().filter(entity => entity.key !== this.ownerKey()));
	protected readonly cameraOptions = computed(() => sceneReferenceOptions(this.cameraTargets()));
	protected readonly orthographicCameraAvailable = computed(() => {
		const mode = this.draft().camera.rig.mode;
		return mode === 'fixed' || mode === 'follow';
	});
	protected readonly cameraLensFields = computed<readonly {
		readonly key: 'verticalHeight' | 'fovDegrees' | 'near' | 'far';
		readonly label: string;
	}[]>(() => [
		this.draft().camera.lens.projection === 'orthographic'
			? {key: 'verticalHeight', label: 'Vertical height (scene units)'}
			: {key: 'fovDegrees', label: 'Vertical field of view (degrees)'},
		{key: 'near', label: 'Near clip'},
		{key: 'far', label: 'Far clip'},
	]);
	protected readonly cameraLensErrors = computed(() => {
		const draft = this.draft();
		if (draft.kind !== 'camera') return {};
		const original = this.original()?.data;
		return validateCameraLens(draft.camera.lens, draft.camera.rig.mode,
			original?.kind === 'camera' ? original.settings.lens : undefined).errors;
	});
	protected readonly candidateError = computed(() => Object.keys(this.cameraLensErrors()).length
		? null : this.candidate().error);
	protected readonly candidate = computed(() => {
		try {
			const draft = this.draft();
			const bodyIssue = this.playerBodyIssue();
			if (draft.kind === 'player_controller' && draft.enabled && bodyIssue) throw new Error(bodyIssue);
			if (this.animationPending()) throw new Error('Wait for animation preparation to finish.');
			if (draft.kind === 'animation' && draft.animation?.environment_time && this.hasAnimator())
				throw new Error('Turn off environment time or remove the Animator from this object.');
			if (this.colliderInvalid()) throw new Error('Finish or discard the invalid collider value.');
			if (draft.kind === 'mesh_renderer') {
				const problem = this.materialFields()?.problem();
				if (problem) throw new Error(problem);
			}
			return {
				value: componentFromDraft(
					this.draft(),
					this.collider(),
					draft.kind === 'camera' ? this.cameraTargets() :
						draft.kind === 'native_behavior' ? this.machineTargets() : this.entities(),
					this.models(),
					this.original(),
					this.scriptTypes(),
					this.scriptSlots(),
                    this.scriptBindings(),
				),
				error: null,
			};
		} catch (error) {
			return { value: null, error: error instanceof Error ? error.message : String(error) };
		}
	});
    protected readonly scriptOptions = computed(() => this.scriptTypes().map(type => ({
        id: type.id, label: type.label, description: type.id,
    })));
    protected readonly scriptType = computed(() => this.scriptTypes().find(type => type.id === this.draft().script.id));
    private readonly scriptObjectOptions = computed(() => {
        const sensors = new Set(this.entities().filter(entity => servesScriptReference(entity, 'trigger_collider'))
            .map(entity => 'entity:' + entity.key));
        const labels = new Map(this.entities().map(entity => [entity.key, entity.name]));
        const byKey = new Map<string, string[]>();
        const roles = Object.entries(this.scriptBindings()).map(([name, key]) => {
            const names = byKey.get(key) ?? [];
            names.push(name);
            byKey.set(key, names);
            return {
                id: 'binding:' + name,
                label: name,
                description: 'Scene binding · ' + (labels.get(key) ?? key),
                keywords: key,
                key
            };
        });
        const objects = this.entityOptions().map(option => ({
            ...option, id: 'entity:' + option.id, keywords: [option.id, ...(byKey.get(option.id) ?? [])].join(' '),
        }));
        const slots = this.scriptSlots().map(slot => ({id: 'slot:' + slot, label: slot, description: 'Prop slot'}));
        return {
            entity: [...objects, ...roles, ...slots],
            trigger_collider: [...objects.filter(option => sensors.has(option.id)),
                ...roles.filter(role => sensors.has('entity:' + role.key)), ...slots],
        };
    });
    protected readonly scriptCanReset = computed(() => {
        const original = this.original()?.data;
        const script = this.scriptType();
        return original?.kind === 'script' && script?.id === original.settings.script_id &&
            script.config_version !== original.settings.config_version && !this.draft().script.resetConfig;
    });
    protected chooseScript(id: string): void {
        if (!this.available() || !this.open() || this.draft().kind !== 'script' ||
            !this.scriptTypes().some(type => type.id === id)) return;
        this.draft.update(value => value.script.id === id ? value : {...value, script: {...scriptDraft(), id}});
    }
    protected resetScriptConfig(): void {
        if (!this.scriptCanReset()) return;
        this.draft.update(value => ({
            ...value,
            script: {...scriptDraft(), id: value.script.id, resetConfig: true},
        }));
    }
    protected scriptValue(field: ScriptField): string | boolean {
        const properties = this.draft().script.properties;
        return Object.hasOwn(properties, field.key) ? properties[field.key] : String(field.default);
    }
    protected scriptChecked(field: ScriptField & {kind: 'boolean'}): boolean {
        const properties = this.draft().script.properties;
        return (Object.hasOwn(properties, field.key) ? properties[field.key] : field.default) === true;
    }
    protected setScriptValue(key: string, next: string | boolean): void {
        this.draft.update(value => ({...value, script: {...value.script, properties: {...value.script.properties, [key]: next}}}));
    }

    protected scriptTargetOptions(field: ScriptReferenceField): readonly SearchPickerOption[] {
        return this.scriptObjectOptions()[field.requires];
    }
    protected scriptTarget(key: string): string {
        const references = this.draft().script.references;
        const reference = Object.hasOwn(references, key) ? references[key] : undefined;
        if (!reference) return '';
        if ('entity' in reference) return 'entity:' + reference.entity;
        return 'scene_binding' in reference ? 'binding:' + reference.scene_binding : 'slot:' + reference.slot;
    }

    protected setScriptTarget(field: ScriptReferenceField, option: string): void {
        if (!this.available() || !this.open() || !this.scriptType()?.references.includes(field)) return;
        if (option ? !this.scriptTargetOptions(field).some(candidate => candidate.id === option) : !field.optional) return;
        this.draft.update(value => {
            const references = Object.fromEntries(Object.entries(value.script.references).filter(([key]) => key !== field.key));
            if (option) {
                const selected = option.startsWith('binding:') ? {scene_binding: option.slice(8)} :
                    option.startsWith('slot:') ? {slot: option.slice(5)} : {entity: option.slice(7)};
                return {...value, script: {...value.script, references: {...references, [field.key]: selected}}};
            }
            return {...value, script: {...value.script, references}};
        });
    }
	protected readonly references = computed<
		readonly {
			key: 'actor' | 'key_trigger' | 'door' | 'key_visual' | 'trigger' | 'visual';
			label: string;
			optional?: boolean;
            usageField?: string;
		}[]
	>(() => {
		if (this.draft().behavior_kind === 'key_door')
			return [
				{ key: 'actor', label: 'Actor' },
                {key: 'key_trigger', label: 'Key sensor', usageField: 'Key trigger'},
				{ key: 'door', label: 'Door' },
				{ key: 'key_visual', label: 'Key visual', optional: true },
			];
		return [
			{ key: 'actor', label: 'Actor' },
            {key: 'trigger', label: 'Trigger sensor', usageField: 'Trigger'},
			{ key: 'visual', label: 'Visual', optional: true },
		];
	});
    protected readonly actionListId = 'component-actions-' + crypto.randomUUID();
	protected readonly prefabListId = `component-prefabs-${crypto.randomUUID()}`;
    protected readonly projectileActionListId = `projectile-actions-${crypto.randomUUID()}`;
    protected readonly projectileLayers = computed(() => {
        const layers = this.editor?.snapshot?.()?.project.physics_layers?.layers ?? [];
        return Array.from({length: PHYSICS_LAYER_COUNT}, (_, bit) => ({
            bit, label: layers.find(layer => layer.bit === bit)?.label ?? `Layer ${bit + 1}`,
        }));
    });

    protected projectileLayerSelected(bit: number): boolean {
        return Boolean(Number(this.draft().projectile.collisionMask) & (1 << bit));
    }

    protected toggleProjectileLayer(bit: number, selected: boolean): void {
        const value = Number(this.draft().projectile.collisionMask);
        const layer = 1 << bit;
        const next = selected ? value | layer : value & ~layer;
        this.fields.projectile.collisionMask().value.set(String(next >>> 0));
    }

	constructor() {
        effect(() => {
            const context = this.contextKey();
            if (context !== this.draftScope?.context) {
                this.adding.set(false);
                this.clipboardMessage.set('');
            }
            const acknowledged = this.acknowledged();
            const waitingForEditor = this.draftTrigger !== null && !this.available();
            if (this.draftScope?.context === context &&
                (waitingForEditor || this.draftScope.acknowledged === acknowledged)) return;
            this.draftScope = {context, acknowledged};
            untracked(() => this.discardDraft());
        });
		effect(() => {
			this.draftOpenChanged.emit(this.open());
		});
		effect(() => {
            const selected = this.selectedChoice();
            const first = this.choices().find(choice => !choice.unavailableReason);
            if ((!selected || selected.unavailableReason) && first) this.selectedKind.set(first.id);
		});
	}

	protected toggleCatalog(button: HTMLButtonElement): void {
        if (!this.available() || this.open()) return;
        if (this.choices().length === 1) {
            this.start(undefined, button);
            return;
        }
        this.adding.update(visible => !visible);
    }

    protected chooseKind(value: string, button: HTMLButtonElement): void {
        const choice = this.choices().find(candidate => candidate.id === value && !candidate.unavailableReason);
        if (!choice || !this.available() || this.open()) return;
        this.selectedKind.set(choice.id);
        this.adding.set(false);
        button.focus();
        this.start(undefined, button);
	}

	protected readonly skyChannels = skyColorChannels;

	protected label(component: ComponentRecord): string {
		if (component.data.kind === 'audio_source') return 'Audio Source';
		if (component.data.kind === 'camera') return 'Camera';
		if (component.data.kind === 'sky') return 'Sky';
        if (component.data.kind === 'light') return 'Light';
        if (component.data.kind === 'particle_emitter') return 'Particle Emitter';
		if (component.data.kind === 'player_controller') return 'Player Controller';
        if (component.data.kind === 'script') {
            const id = component.data.settings.script_id;
            return this.scriptTypes().find(script => script.id === id)?.label ?? 'Script: ' + id;
        }
		if (component.data.kind === 'native_behavior')
			return {
				key_door: 'Key and Door',
				collectible: 'Collectible',
				timed_spawner: 'Timed Spawner',
                projectile: 'Projectile',
                projectile_launcher: 'Projectile Launcher',
				state_machine: 'State Machine',
			}[component.data.behavior.kind];
        return this.typeLabel(component.data.kind);
    }

    private typeLabel(kind: ComponentData['kind']): string {
        return this.types().find(type => type.kind === kind)?.label ??
            kind.split('_').map(word => word[0].toUpperCase() + word.slice(1)).join(' ');
    }

    protected inputAssetId(ref: InputActionsRef): string { return ref.kind === 'asset' ? ref.asset_id : ''; }

    protected inputSource(ref: InputActionsRef): string {
        if (ref.kind === 'project_default') return 'Project Input';
        return this.inputActionAssets().find(asset => asset.id === ref.asset_id)?.path ?? 'Unavailable Input Actions asset';
    }

    protected chooseInputAsset(id: string): void {
        if (!this.available() || !this.open() || !this.inputActionAssetsEnabled() ||
            this.draft().kind !== 'player_controller') return;
        if (id && !this.inputActionAssets().some(asset => asset.id === id)) return;
        const input: InputActionsRef = id ? {kind: 'asset', asset_id: id} : {kind: 'project_default'};
        this.fields.playerController.input().value.set(input);
    }

    protected pinned(kind: ComponentData['kind']): boolean {
        return (kind === 'interactable' || kind === 'audio_source') && this.interactablePinned();
    }

    protected componentChangesAllowed(kind: ComponentData['kind']): boolean {
        return !isSurfaceComponent(kind) && !this.pinned(kind);
    }

    protected modelLabel(path: string, id?: string | null): string {
        return this.meshModels().find(model => id ? model.asset_id === id : model.path === path)?.name ?? path;
    }

    protected chooseMeshModel(path: string): void {
        if (!this.available() || !this.open() || this.draft().kind !== 'mesh_renderer' ||
            !this.meshModels().some(model => model.path === path) || path === this.draft().model_path) return;
        this.draft.update(value => ({...value, model_path: path, mesh_index: '', mesh_id: ''}));
    }

    protected chooseMeshIdentity(id: string): void {
        if (!this.available() || !this.open() || this.draft().kind !== 'mesh_renderer') return;
        const mesh = this.modelMeshOptions().find(candidate => candidate.id === id);
        if (id && !mesh) return;
        this.draft.update(value => ({
            ...value, mesh_id: id, mesh_index: mesh ? String(mesh.index) : value.mesh_index,
        }));
    }

    protected scriptAssignment(id: string): string {
        return this.scriptTypes().find(type => type.id === id)?.label ?? 'Unavailable script · ' + id;
    }

    protected behaviorAssignment(kind: string): string {
        switch (kind) {
            case 'key_door': return 'Key and Door';
            case 'collectible': return 'Collectible';
            case 'timed_spawner': return 'Timed Spawner';
            case 'projectile':
                return 'Projectile';
            case 'projectile_launcher':
                return 'Projectile Launcher';
            case 'state_machine': return 'State Machine';
            default: return kind;
        }
    }

    protected audioClipPath(id: string | undefined): string {
        return id ? this.audioClips().find(clip => clip.asset_id === id)?.path ?? 'Audio Clip unavailable'
            : 'No Audio Clip assigned';
    }

    protected chooseAudioClip(id: string): void {
        if (!this.available() || !this.open() || this.draft().kind !== 'audio_source') return;
        if (!id || this.audioClips().some(clip => clip.asset_id === id)) this.fields.audioSource.clipId().value.set(id);
    }

    protected chooseSkyPanorama(id: string): void {
        if (this.available() && this.open() && this.draft().kind === 'sky') {
            this.fields.sky.panorama().value.set(id);
        }
    }

    protected allowAudioDrop(event: DragEvent): void {
        const transfer = event.dataTransfer;
        if (!this.available() || this.assetGeneration() === null || !transfer?.types.includes(audioClipDragType)) return;
        event.preventDefault();
        transfer.dropEffect = 'copy';
    }

    protected dropAudioClip(event: DragEvent): void {
        const id = readAudioClipDrag(event.dataTransfer, this.assetGeneration());
        if (id === null || !this.audioClips().some(clip => clip.asset_id === id)) return;
        event.preventDefault();
        this.chooseAudioClip(id);
    }

    protected copyValues(component: ComponentRecord): void {
        this.clipboard.copy(component);
        this.clipboardMessage.set(this.label(component) + ' values copied');
    }

    protected pasteValues(target: ComponentRecord, button: HTMLButtonElement): void {
        const source = this.clipboard.compatible(target);
        if (!source || this.open() || !this.available() || !this.componentChangesAllowed(target.data.kind)) return;
        this.start(target, button);
        if (!this.open() || this.original() !== target) return;
        // Keep the target as the optimistic concurrency guard and the owner of the attachment.
        const pasted = componentDraft(target.data.kind, target.id, this.ownerKey(), structuredClone(source));
        this.draft.set({...pasted, enabled: target.enabled});
        if (source.data.kind === 'collider') this.changeCollider(structuredClone(source.data.collider));
        this.clipboardMessage.set('Review the pasted values and apply or discard this draft.');
    }

    protected start(component?: ComponentRecord, button?: HTMLButtonElement): void {
		if (!this.available() || this.open()) return;
        const choice = this.selectedChoice();
        if (!component && (!choice || choice.unavailableReason)) return;
        const kind = component?.data.kind ?? choice?.id;
        if (!kind) return;
        if (kind === 'controls_graph' || (!component && kind === 'animator' &&
            this.specialistAttachments().some(attachment => attachment.id === kind))) {
            this.specialistAttachmentRequested.emit(kind);
            return;
        }
        if (!this.componentChangesAllowed(kind)) return;
        const context = this.contextKey();
        this.adding.set(false);
        this.clipboardMessage.set('');
        this.draftTrigger = {button: button ?? null, context};
        this.initializeDraft(kind, component);
        if (button) {
            afterNextRender(() => {
                if (!this.open() || this.contextKey() !== context) return;
                const form = this.draftForm()?.nativeElement;
                if (form?.closest('[hidden]')) return;
                form?.scrollIntoView?.({block: 'start'});
                form?.focus({preventScroll: true});
            }, {injector: this.injector});
        }
    }

    private initializeDraft(kind: ComponentData['kind'], component?: ComponentRecord): void {
        this.original.set(component);
        const draft = componentDraft(kind, component?.id ?? crypto.randomUUID(), this.ownerKey(), component);
        this.draft.set(draft);
        if (kind === 'mesh_renderer' && (this.pbrMaterialsAvailable() || this.materialAssetsAvailable())) {
            void this.editor?.assets().catch(() => undefined);
        }
		this.collider.set(
			component?.data.kind === 'collider' ? component.data.collider : this.initialCollider() ?? defaultCollider('box')!,
		);
		this.colliderInvalid.set(false);
        this.draftBaseline.set(this.draftSnapshot());
		this.open.set(true);
	}

    revealReference(id: string, field: string): void {
        this.expand(id);
        const component = this.components().find(record => record.id === id);
        if (!component) return;
        const context = this.contextKey();
        if (!this.open()) this.start(component);
        afterNextRender(() => {
            if (this.contextKey() !== context) return;
            const host = this.host.nativeElement;
            const reference = this.open() && this.original()?.id === id
                ? [...host.querySelectorAll<HTMLElement>('[data-component-reference-field]')]
                    .find(element => element.dataset['componentReferenceField'] === field)
                : undefined;
            const selector = 'input:enabled, select:enabled';
            const control = reference?.matches(selector) ? reference : reference?.querySelector<HTMLElement>(selector);
            const article = [...host.querySelectorAll<HTMLElement>('[data-reference-component]')]
                .find(element => element.dataset['referenceComponent'] === id);
            const matchingDraft = this.open() && this.original()?.id === id ? this.draftForm()?.nativeElement : null;
            const destination = control ?? matchingDraft ?? article;
            if (destination?.closest('[hidden]')) return;
            destination?.scrollIntoView?.({block: 'nearest'});
            destination?.focus({preventScroll: true});
        }, {injector: this.injector});
    }

    private draftSnapshot(): string {
        const draft = this.draft();
        return JSON.stringify(draft.kind === 'collider' ? [draft, this.collider()] : draft);
    }

    draftDirty(): boolean {
        return this.open() && (this.colliderInvalid() || this.draftSnapshot() !== this.draftBaseline());
    }

    discardDraft(): void {
        this.clipboardMessage.set('');
        const focused = this.focusedComponent();
        if (focused) {
            this.initializeDraft(focused.data.kind, focused);
        } else {
            this.open.set(false);
            this.colliderInvalid.set(false);
            this.restoreDraftFocus();
        }
    }

    private restoreDraftFocus(): void {
        const trigger = this.draftTrigger;
        this.draftTrigger = null;
        if (!trigger || trigger.context !== this.contextKey()) return;
        afterNextRender(() => {
            if (trigger.context !== this.contextKey() || this.open()) return;
            const button = trigger.button;
            const control = button?.isConnected && !button.disabled && !button.closest('[hidden]')
                ? button : this.heading()?.nativeElement;
            if (control?.closest('[hidden]')) return;
            control?.scrollIntoView?.({block: 'nearest'});
            control?.focus({preventScroll: true});
        }, {injector: this.injector});
    }

    prepareEdit(): ComponentEditIntent | null {
        const component = this.candidate().value;
        if (!component || !this.componentChangesAllowed(component.data.kind) || !this.available() || !this.open()) return null;
        const original = this.original();
        return {kind: original ? 'replace' : 'add', component, expected: original ? JSON.stringify(original) : null};
    }

    protected submit(): void {
        const intent = this.prepareEdit();
        if (intent) this.actionRequested.emit(intent);
    }

	protected toggle(component: ComponentRecord): void {
        if (this.available() && !this.open() && this.componentChangesAllowed(component.data.kind))
			this.actionRequested.emit({
				kind: 'enabled',
				component_id: component.id,
				enabled: !component.enabled,
				expected: JSON.stringify(component),
			});
	}

	protected remove(component: ComponentRecord): void {
        if (this.available() && !this.open() && this.componentChangesAllowed(component.data.kind))
			this.actionRequested.emit({
				kind: 'remove',
				component_id: component.id,
				expected: JSON.stringify(component),
			});
	}

	protected changeCollider(collider: Collider): void {
		this.collider.set(collider);
		this.colliderInvalid.set(false);
	}
	protected changeInteraction(change: ColliderInteractionChange): void {
		this.changeCollider(changeColliderInteraction(this.collider(), change));
	}
	protected shape(kind: ColliderKind): void {
		const collider = replaceColliderShape(kind, this.collider());
		if (collider) this.changeCollider(collider);
		else this.colliderInvalid.set(true);
	}
	protected resetCollider(): void {
		const original = this.original();
		this.changeCollider(
			original?.data.kind === 'collider' ? original.data.collider : defaultCollider('box')!,
		);
	}
	protected addBinding(): void {
		if (this.draft().bindings.length < 32)
			this.draft.update((value) => ({
				...value,
				bindings: [...value.bindings, { name: '', target: '' }],
			}));
	}
	protected machineChanged(machine: MachineDefinition): void {
		this.draft.update((draft) => ({ ...draft, machine }));
	}
	protected materialChanged(materialBinding: BindingDraft): void {
		this.draft.update(draft => ({...draft, materialBinding}));
	}
	protected animationChanged(animation: AnimationSettings): void {
		this.draft.update((draft) => ({ ...draft, animation }));
	}
	protected binding(index: number, field: 'name' | 'target', value: string): void {
		this.draft.update((draft) => ({
			...draft,
			bindings: draft.bindings.map((binding, position) =>
				position === index ? { ...binding, [field]: value } : binding,
			),
		}));
	}
	protected removeBinding(index: number): void {
		this.draft.update((draft) => ({
			...draft,
			bindings: draft.bindings.filter((_, position) => position !== index),
		}));
	}
}
