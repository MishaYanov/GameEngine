import {ActionError} from '../../components/action-error/action-error';
import {
    afterNextRender,
    Component,
    computed,
    effect,
    ElementRef,
    inject,
    Injector,
    input,
    output,
    signal,
    viewChild
} from '@angular/core';
import {Drawer} from "../../../../shared/components/drawer/drawer";
import {EditorPane} from "../../../../shared/components/pane/pane";
import {NgTemplateOutlet} from '@angular/common';
import {EditorIcon, type EditorIconName} from '../../../../shared/icons/editor-icon';
import {AUTHORING_DRAWER_CONFIG} from '../agent-drawer/authoring-drawer';
import type {Collider, EntityKey, SceneEntity, Vec3} from '../../../../core/editor/editor.models';
import {LIGHT_KIND_LABELS} from '../../../../core/editor/lighting.models';
import {formatInspectorNumber} from '../../../../core/editor/authoring-number';
import {EditorService, type WorkspaceAssetScope} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {type Vector3Change, Vector3Field} from '../../../../shared/components/vector3-field/vector3-field';
import type {InspectorField, MeshSetupEdit, TransformFieldEdit} from '../scene-editing.service';
import {ColliderInspector} from '../collider/collider-inspector';
import type {ColliderInteractionChange, ColliderKind} from '../collider/collider';
import {BatchTransformInspector} from './batch-transform-inspector';
import {BatchMeshSetup} from './batch-mesh-setup';
import {PathInspector} from './path-inspector';
import type {PathPlacement} from './path-placement';
import {SceneComponentInspector} from '../components/scene-component-inspector';
import {LinkedPrefabInspector} from '../prefabs/linked-prefab-inspector';
import {
    inspectorAddressKey,
    type InspectorSubject,
    linkedInspectorRoot,
    linkedInspectorSubject,
    type LinkedInspectorTarget,
    sameLinkedInspectorTarget,
    sceneInspectorSubject,
    watchLinkedInspectorAddress,
} from './inspector-subject';

export type {InspectorField} from '../scene-editing.service';
export type TransformProperty = TransformFieldEdit['field'];
export type InspectorTransformChange = TransformFieldEdit;

let nextInspectorId = 0;

@Component({
    selector: 'inspector-panel',
    imports: [
        ActionError,
        Drawer,
        NgTemplateOutlet,
        EditorPane,
        EditorIcon,
        Vector3Field,
        ColliderInspector,
        SceneComponentInspector,
        BatchTransformInspector,
        BatchMeshSetup,
        PathInspector,
        LinkedPrefabInspector,
    ],
    templateUrl: './inspector-panel.html',
    styleUrls: ['./inspector-panel.scss', './inspector-toolbar.scss'],
})
export class InspectorPanel {
    readonly entity = input<SceneEntity | null>(null);
    readonly batchSelection = input<readonly SceneEntity[]>([]);
    readonly batchTransformRequested = output<TransformFieldEdit>();
    readonly batchMeshSetupRequested = output<MeshSetupEdit>();
    readonly pathPlacementRequested = output<readonly PathPlacement[]>();
    readonly activationRequested = output<boolean>();
    readonly lockRequested = output<void>();
    readonly askAgentRequested = output<void>();
    protected readonly canAskAboutObject = computed(() => !!this.subject() && this.snapshot()?.mode === 'edit');
    protected readonly objectKind = computed<{label: string; icon: EditorIconName}>(() => {
        const object = this.entity();
        if (object?.linked_prefab) return {label: 'Linked Prop', icon: 'link'};
        if (this.linkedMemberRoot()) return {label: 'Linked Prop object', icon: 'link'};
        if (object?.camera) return {label: 'Camera', icon: 'camera'};
        if (object?.light) {
            const label = `${LIGHT_KIND_LABELS[object.light.settings.kind]} Light`;
            return {label, icon: 'light'};
        }
        if (object?.sky) return {label: 'Sky', icon: 'sky'};
        if (object?.particle_emitter) return {label: 'Particle Emitter', icon: 'particle'};
        return object?.renderable ? {label: 'Mesh object', icon: 'cube'} : {label: 'Scene object', icon: 'object'};
    });
    protected readonly objectLocation = computed(() => {
        const document = this.snapshot()?.document;
        const object = this.entity();
        if (!object || !document) return '';
        const lookup = new Map(document.entities.map(entity => [entity.key, entity]));
        const ancestors: string[] = [];
        let current = object;
        while (current.parent && ancestors.length < 8) {
            const parent = lookup.get(current.parent);
            if (!parent || parent.key === object.key) break;
            ancestors.unshift(parent.name);
            current = parent;
        }
        const organization = document.organization;
        const folders = new Map(organization?.folders.map(folder => [folder.id, folder]));
        let folder = organization?.root_membership[current.key];
        while (folder && ancestors.length < 12) {
            const entry = folders.get(folder);
            if (!entry) break;
            ancestors.unshift(entry.name);
            folder = entry.parent ?? '';
        }
        return ancestors.join(' / ') || 'Scene root';
    });

    protected focusComponents(section: HTMLElement): void {
        section.scrollIntoView({block: 'start'});
        const firstAction = section.querySelector<HTMLElement>('button:not([disabled])');
        (firstAction ?? section).focus({preventScroll: true});
    }
    readonly embedded = input(false);
    readonly drawerMaxWidth = input('45%');
    readonly contextKey = input('');
    readonly editable = input(false);
    readonly editError = input<string | null>(null);
    readonly needsRecovery = input(false);
    readonly errorDismissed = output<void>();
    readonly editStarted = output<InspectorField>();
    readonly nameChanged = output<string>();
    readonly transformChanged = output<InspectorTransformChange>();
    readonly transformResetRequested = output<TransformProperty | 'all'>();
    readonly colliderChanged = output<Collider>();
    readonly colliderInvalid = output<void>();
    readonly colliderShapeChanged = output<ColliderKind>();
    readonly colliderInteractionChanged = output<ColliderInteractionChange>();
    readonly editCommitted = output<void>();
    readonly editCancelled = output<void>();
    readonly physicsLayersRequested = output<void>();
    private readonly element = inject<ElementRef<HTMLElement>>(ElementRef).nativeElement;
    private readonly injector = inject(Injector);
    private readonly drawer = viewChild(Drawer);
    private readonly parentDrawer = inject(Drawer, {optional: true});
    private readonly components = viewChild(SceneComponentInspector);
    private readonly editor = inject(EditorService, {optional: true});
    protected readonly bulkMeshSetupAvailable = computed(() => this.editor?.capabilities?.()?.commands
        .some(command => command.name === 'setup_selected_meshes') ?? false);
    private readonly viewport = inject(ViewportEditorService, {optional: true});

    protected readonly catalogCollider = computed(() => this.editor?.capabilities()?.component_types?.some(type =>
        type.kind === 'collider') === true);
    protected readonly physicsLayersAvailable = computed(() => this.editor?.capabilities()?.commands?.some(command =>
        command.name === 'set_project') === true);
    protected readonly activationAvailable = computed(() => this.editor?.capabilities()?.commands?.some(command =>
        command.name === 'set_object_active') === true);
    protected readonly activationEditable = computed(() =>
        this.editable() && this.entity() !== null && this.snapshot() !== null && !this.linkedMemberRoot(),
    );
    protected readonly readOnlyReason = computed(() => {
        if (this.editable()) return null;
        const snapshot = this.snapshot();
        if (snapshot?.mode === 'play') return 'Stop Play to edit this object.';
        if (snapshot?.transaction) return 'Finish the current edit to change this object.';
        return 'This object is read-only.';
    });
    protected readonly inactiveAncestor = computed(() => {
        const entities = this.snapshot()?.document.entities;
        const selected = this.entity();
        if (!entities || !selected?.parent) return null;
        const lookup = new Map(entities.map(entity => [entity.key, entity]));
        let ancestor = lookup.get(selected.parent);
        for (let depth = 0; ancestor && depth < entities.length; depth++) {
            if (ancestor.active === false) return ancestor.name;
            ancestor = ancestor.parent ? lookup.get(ancestor.parent) : undefined;
        }
        return null;
    });

    protected setActive(input: HTMLInputElement): void {
        const active = input.checked;
        input.checked = this.entity()?.active !== false;
        this.activationRequested.emit(active);
    }

    protected readonly aliasNotice = signal('');
    protected readonly aliasPending = signal(false);
    protected readonly canEditAliases = computed(() => this.editable() && this.snapshot()?.mode === 'edit' &&
        this.editor?.capabilities()?.commands?.some(command => command.name === 'set_scene_binding') === true);
    protected readonly aliases = computed(() => {
        const key = this.entity()?.key;
        return Object.entries(this.snapshot()?.document.bindings ?? {})
            .filter(([, target]) => target === key).map(([alias]) => alias);
    });

    constructor() {
        effect(() => {
            const key = this.selectionIdentity();
            if (key === this.selectedKey) return;
            this.selectedKey = key;
            this.nameEntity.set(null);
            this.invalidName.set(false);
            this.aliasNotice.set('');
        });
    }

    protected async copyObjectId(key: string): Promise<void> {
        const address = this.identityFor(key);
        try {
            await navigator.clipboard.writeText(key);
            if (this.selectionIdentity() === address) this.aliasNotice.set('Object ID copied.');
        } catch {
            if (this.selectionIdentity() === address) this.aliasNotice.set('Select the ID text to copy it manually.');
        }
    }

    protected async changeAlias(raw: string, remove: boolean, key: EntityKey): Promise<boolean> {
        const editor = this.editor;
        const snapshot = this.snapshot();
        if (!editor || !snapshot || !this.canEditAliases() || this.aliasPending() || this.entity()?.key !== key) return false;
        const alias = raw.trim();
        if (!/^[A-Za-z0-9_-]{1,64}$/.test(alias)) {
            this.aliasNotice.set('Use 1–64 letters, digits, hyphens, or underscores.');
            return false;
        }
        if (remove && !this.aliases().includes(alias)) return false;
        const address = this.identityFor(key);
        this.aliasPending.set(true);
        try {
            await editor.execute({
                type: 'set_scene_binding', scene_id: snapshot.active_scene_id, name: alias,
                target: remove ? {kind: 'clear'} : {kind: 'assign_new', key},
            }, editor.workspaceGeneration(), snapshot.revision);
            const selected = this.selectionIdentity() === address;
            if (selected) this.aliasNotice.set(remove ? 'Script ID removed.' : 'Script ID added.');
            return selected;
        } catch (cause) {
            if (this.selectionIdentity() === address) this.aliasNotice.set(cause instanceof Error ? cause.message : String(cause));
            return false;
        } finally {
            this.aliasPending.set(false);
        }
    }

    protected readonly positionLinked = signal(false);
    protected readonly rotationLinked = signal(false);
    protected readonly scaleLinked = signal(false);
    protected readonly drawerConfig = AUTHORING_DRAWER_CONFIG;
    protected readonly search = signal('');
    protected readonly query = computed(() => this.search().trim().toLowerCase());
    protected readonly favoriteKinds = signal<readonly string[]>([]);
    protected readonly transformOpen = signal(true);
    protected readonly transformVisible = computed(() =>
        this.matches('position') || this.matches('rotation') || this.matches('scale'));
    protected readonly modified = computed(() => {
        const value = this.entity()?.transform;
        return {
            position: value?.position.some(n => n !== 0) ?? false,
            rotation: value?.rotation.some(n => n !== 0) ?? false,
            scale: value?.scale.some(n => n !== 1) ?? false,
        };
    });

    protected matches(field: TransformProperty): boolean {
        return ('local transform ' + field).includes(this.query());
    }

    // A pin is a live reference only. Every editable control still targets the current selection.
    private readonly pin = signal<{key: EntityKey; identity: string} | null>(null);
    protected readonly pinned = computed(() => {
        const pin = this.pin();
        if (!pin || pin.identity !== this.identityFor(pin.key)) return null;
        return this.snapshot()?.document.entities.find(entity => entity.key === pin.key) ?? null;
    });
    protected readonly canPin = computed(() => !!this.snapshot());
    protected readonly comparison = computed(() => {
        const transform = this.pinned()?.transform;
        if (!transform) return [];
        const format = (values: readonly number[]) => values.map(formatInspectorNumber).join('   ');
        return [
            ['Position · m', format(transform.position)],
            ['Rotation · °', format(transform.rotation.map(value => value * 180 / Math.PI))],
            ['Scale', format(transform.scale)],
        ];
    });

    protected togglePin(key: EntityKey): void {
        this.pin.set(this.pinned()?.key === key ? null : {key, identity: this.identityFor(key)});
    }

    focus(): void {
        const target = this.element.querySelector<HTMLElement>('[data-reference-entity], .placeholder, [aria-label="Selected objects"]');
        target?.scrollIntoView?.({block: 'nearest'});
        target?.focus({preventScroll: true});
    }

    private readonly snapshot = computed(() => this.editor?.snapshot() ?? null);
    private readonly nativeGeneration = computed(() => this.viewport?.state()?.workspace_generation ?? null);
    private readonly scope = computed<WorkspaceAssetScope | null>(() => {
        const snapshot = this.snapshot();
        const nativeGeneration = this.nativeGeneration();
        return this.editor && snapshot && nativeGeneration !== null
            ? {workspaceGeneration: this.editor.workspaceGeneration(), nativeGeneration, revision: snapshot.revision}
            : null;
    });
    protected readonly linkedMemberRoot = computed(() => {
        const snapshot = this.snapshot();
        const object = this.entity();
        return snapshot && object ? linkedInspectorRoot(object, snapshot.document.entities) : null;
    });
    private readonly linkedTarget = computed<LinkedInspectorTarget | null>(() => {
        const snapshot = this.snapshot(), object = this.entity(), scope = this.scope();
        if (!snapshot || !object || !scope || snapshot.transaction !== null || snapshot.selection[0] !== object.key) return null;
        const root = this.linkedMemberRoot();
        return root ? {scene: snapshot.active_scene_id, object: object.key, root, scope} : null;
    }, {equal: sameLinkedInspectorTarget});
    private readonly linkedAddress = watchLinkedInspectorAddress(this.editor, this.linkedTarget);
    readonly subject = computed<InspectorSubject | null>(() => {
        const snapshot = this.snapshot(), object = this.entity(), scope = this.scope();
        if (!snapshot || !object || !scope || snapshot.selection[0] !== object.key) return null;
        const target = this.linkedTarget();
        if (target) return linkedInspectorSubject(snapshot, target, this.linkedAddress(), this.editable());
        if (snapshot.transaction !== null && this.linkedMemberRoot()) return null;
        return sceneInspectorSubject(snapshot, object.key, scope, this.editable());
    });

    // The rendered entity remains stable while its optional semantic linked address loads.
    private readonly selectionIdentity = computed(() => {
        const entity = this.entity();
        return entity ? this.identityFor(entity.key) : null;
    });
    protected readonly selectedEntities = computed(() => {
        const entity = this.entity(), identity = this.selectionIdentity();
        return entity && identity ? [{identity, entity}] : [];
    });
    protected readonly singleSelection = computed(() => this.batchSelection().length > 1 ? [] : this.selectedEntities());
    protected readonly rotationDegrees = computed<Vec3>(() => {
        const radians = this.entity()?.transform.rotation ?? [0, 0, 0];
        return [radians[0] * 180 / Math.PI, radians[1] * 180 / Math.PI, radians[2] * 180 / Math.PI];
    });
    private readonly nameEntity = signal<string | null>(null);
    protected readonly nameDraft = signal('');
    protected readonly invalidName = signal(false);
    protected readonly nameErrorId = `inspector-name-error-${nextInspectorId++}`;
    protected readonly nameValue = computed(() => this.nameEntity() !== null && this.nameEntity() === this.selectionIdentity()
        ? this.nameDraft()
        : this.entity()?.name ?? '');
    private initialName = '';
    private selectedKey: string | null = null;
    private readonly linked = {
        position: this.positionLinked,
        rotation: this.rotationLinked,
        scale: this.scaleLinked,
    };

    protected async addAlias(field: HTMLInputElement, key: EntityKey): Promise<void> {
        const name = field.value;
        if (await this.changeAlias(name, false, key) && field.value === name) field.value = '';
    }

    revealReference(key: string, componentId?: string, section?: 'prefab', slot?: string, field?: string): void {
        this.search.set('');
        this.transformOpen.set(true);
        if (componentId) this.components()?.expand(componentId);
        const identity = this.identityFor(key);
        const focus = () => {
            if (this.selectionIdentity() !== identity) return;
            const components = this.components();
            if (components && componentId !== undefined && field !== undefined &&
                components.revealReference(componentId, field)) return;
            const matching = componentId === undefined ? null :
                [...this.element.querySelectorAll<HTMLElement>('[data-reference-component]')]
                    .find(component => component.dataset['referenceComponent'] === componentId && !component.closest('[hidden]'));
            const prefab = section === 'prefab' ? this.element.querySelector<HTMLElement>('[data-reference-prefab]') : null;
            const binding = slot === undefined ? null : [...(prefab?.querySelectorAll<HTMLElement>('[data-prefab-slot]') ?? [])]
                .find(element => element.dataset['prefabSlot'] === slot);
            const control = matching ?? binding ?? prefab ??
                this.element.querySelector<HTMLElement>('[data-reference-entity]');
            control?.scrollIntoView?.({block: 'nearest'});
            control?.focus({preventScroll: true});
        };
        afterNextRender(() => {
            if (this.selectionIdentity() !== identity) return;
            const drawer = this.drawer() ?? this.parentDrawer;
            if (drawer && (drawer.collapsed() || !drawer.isExpanded())) {
                drawer.config.update(config => ({...config, collapsed: false, expanded: true}));
                afterNextRender(focus, {injector: this.injector});
            } else focus();
        }, {injector: this.injector});
    }

    private identityFor(object: EntityKey): string {
        const snapshot = this.snapshot();
        if (!snapshot || !this.editor) return JSON.stringify([this.contextKey(), object]);
        return inspectorAddressKey({kind: 'scene', scene: snapshot.active_scene_id, object},
            this.editor.workspaceGeneration(), this.nativeGeneration());
    }

    protected startName(input: HTMLInputElement): void {
        if (!this.editable() || this.nameEntity() === this.selectionIdentity()) return;
        this.initialName = input.value;
        this.nameEntity.set(this.selectionIdentity());
        this.nameDraft.set(input.value);
        this.invalidName.set(false);
        this.editStarted.emit('name');
    }

    protected changeName(input: HTMLInputElement): void {
        if (!this.editable()) return;
        this.startName(input);
        this.nameDraft.set(input.value);
        const invalid = input.value.trim().length === 0;
        this.invalidName.set(invalid);
        this.nameChanged.emit(input.value);
    }

    protected finishName(input: HTMLInputElement): void {
        if (this.nameEntity() === null) return;
        this.nameEntity.set(null);
        this.invalidName.set(false);
        input.value = this.entity()?.name ?? '';
        this.editCommitted.emit();
    }

    protected nameKeydown(event: KeyboardEvent, input: HTMLInputElement): void {
        if (event.key !== 'Enter' && event.key !== 'Escape') return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key === 'Escape' && this.nameEntity() !== null) {
            this.nameEntity.set(null);
            this.invalidName.set(false);
            input.value = this.initialName;
            this.editCancelled.emit();
        } else if (event.key === 'Enter') {
            this.finishName(input);
        }
        input.blur();
    }

    protected changeTransform(field: TransformProperty, change: Vector3Change): void {
        this.transformChanged.emit({
            field,
            axis: change.axis,
            value: field === 'rotation' ? change.value * Math.PI / 180 : change.value,
            linked: this.linked[field](),
        });
    }
}
