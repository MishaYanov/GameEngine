import {afterNextRender, Component, computed, ElementRef, inject, Injector, input, output, signal, viewChild} from '@angular/core';
import type {ComponentRecord} from '../../../../core/editor/editor-components';
import type {EntityKey} from '../../../../core/editor/editor.models';
import {
    isVariantComponentKind, type NestedPropPlacement, type NestedPropPlacementRequest, type PrefabVariantComponentKind,
    type RemovedVariantChild,
} from '../../../../core/editor/linked-prefabs.models';
import {PropVariantObject} from './prop-variant-object';
import {PropVariantStructure} from './prop-variant-structure';
import {PropVariantRecovery} from './prop-variant-recovery';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {canEditPropComponent, canEditVariantComponent, type PropWorkspaceObject, PropWorkspaceService} from './prop-workspace.service';
import {PropPreviewService} from './prop-preview.service';
import {PropObjectEditor} from './prop-object-editor';
import {NestedPropEditor} from './nested-prop-editor';
import {EditorService} from '../../../../core/editor/editor.service';
import type {AudioAuditionScope} from '../../../../core/editor/audio-source.models';
import {PropAssetSelection} from '../prefabs/prop-asset-selection';
import {ComponentEditor} from '../components/component-editor';
import {ComponentWorkspaceSession, type ComponentWorkspaceKind} from '../components/component-workspace-session';

const variantComponentLabels: Record<PrefabVariantComponentKind, string> = {
    mesh_renderer: 'Mesh Renderer',
    collider: 'Collider',
    character_controller: 'Character Controller',
    animation: 'Animation',
    particle_emitter: 'Particle Emitter',
    light: 'Light',
};

interface PlacementRefresh {
    readonly draftId: string;
    readonly placementId: string;
    readonly previous: string;
    readonly next: string;
}

@Component({
    selector: 'editor-prop-workspace',
    imports: [EditorIcon, PropObjectEditor, PropVariantObject, PropVariantStructure, PropVariantRecovery,
        NestedPropEditor, ComponentEditor],
    templateUrl: './prop-workspace.html',
    styleUrl: './prop-workspace.scss',
})
export class PropWorkspace {
    readonly closed = output<void>();
    readonly inspectorVisible = input(true);
    protected readonly prop = inject(PropWorkspaceService);
    private readonly componentWorkspace = inject(ComponentWorkspaceSession, {optional: true});
    protected readonly componentWorkspaceAvailable = computed(() =>
        this.componentWorkspace !== null && this.prop.inspectorSubject()?.access === 'prop-edit');
    protected readonly preview = inject(PropPreviewService);
    private readonly injector = inject(Injector);
    private readonly editor = inject(EditorService);
    private readonly propAssets = inject(PropAssetSelection, {optional: true});
    protected readonly sourceInAssets = computed(() => {
        const document = this.prop.document();
        return document?.kind === 'source' ? document.draft.asset_id : null;
    });
    protected openComponentWorkspace(view: ComponentWorkspaceKind, componentId: string): void {
        const subject = this.prop.inspectorSubject();
        if (subject?.access === 'prop-edit') void this.componentWorkspace?.open(view, subject, componentId);
    }

    protected readonly assetGeneration = this.editor.workspaceGeneration;
    protected readonly authoringTypes = computed(() => this.editor.capabilities()?.component_types?.filter(
        type => (this.variant() ? canEditVariantComponent(type.kind) : canEditPropComponent(type.kind)) &&
            (type.kind !== 'script' || this.scriptTypes().length > 0),
    ) ?? []);
    protected readonly scriptTypes = computed(() => this.editor.capabilities()?.object_scripts ?? []);
    protected readonly variant = computed(() => this.prop.draft()?.variant);
    protected readonly localChildren = computed(() => new Set(this.variant()?.structure?.added_entities?.map(entity => entity.key)));
    protected readonly removedChildren = computed<readonly RemovedVariantChild[]>(() => {
        const variant = this.variant();
        const named = new Map(variant?.removed_children?.map(child => [child.key, child]));
        return variant?.structure?.removed_entities?.map(key => named.get(key) ?? {key, name: key, parent: null}) ?? [];
    });
    private readonly componentChanges = computed(() => {
        const key = this.prop.selectedObject()?.key;
        return this.variant()?.structure?.components?.filter(change => change.source_entity === key) ?? [];
    });
    protected readonly structuralComponentOverrides = computed(() => {
        const key = this.prop.selectedObject()?.key;
        const removed = new Map(this.variant()?.removed_components?.filter(change => change.source_entity === key)
            .map(change => [change.component_id, change.kind]));
        return this.componentChanges().map(change => {
            const kind = change.value?.data.kind ?? removed.get(change.component_id);
            const label = kind ? this.editor.capabilities()?.component_types?.find(type => type.kind === kind)?.label ??
                (isVariantComponentKind(kind) ? variantComponentLabels[kind] : kind.replaceAll('_', ' ')) : change.component_id;
            return {...change, label};
        });
    });
    protected readonly componentOrigins = computed(() => {
        const variant = this.variant(), object = this.prop.selectedObject();
        if (!variant || !object) return undefined;
        const local = this.localChildren().has(object.key);
        const changed = new Set(this.componentChanges().map(change => change.component_id));
        const legacy = new Set(variant.overrides.filter(override => override.target.source_entity === object.key)
            .map(override => override.target.property.kind));
        return new Map(object.components.map(component => [component.id,
            local || changed.has(component.id) ? 'Local' :
                (isVariantComponentKind(component.data.kind) && legacy.has(component.data.kind) ? 'Overridden here' : 'Inherited'),
        ]));
    });
    protected readonly authoringComponents = computed(() => this.prop.selectedObject()?.components.filter(
        record => this.canEditComponent(record),
    ) ?? []);
    protected readonly managedElsewhere = computed(() => this.prop.selectedObject()?.components.filter(
        record => !this.canEditComponent(record),
    ) ?? []);
    protected readonly componentOverrides = computed(() => {
        const key = this.prop.selectedObject()?.key;
        const changed = new Set(this.componentChanges().map(change => change.component_id));
        return this.variant()?.overrides.flatMap(override => {
            const kind = override.target.property.kind;
            if (override.target.source_entity !== key || !isVariantComponentKind(kind) || override.value.kind !== 'component' ||
                (override.value.value && changed.has(override.value.value.id))) return [];
            return [{target: override.target, label: variantComponentLabels[kind], removed: override.value.value === null}];
        }) ?? [];
    });

    private canEditComponent(record: ComponentRecord): boolean {
        return this.variant() ? canEditVariantComponent(record.data.kind) : canEditPropComponent(record.data.kind);
    }
    protected readonly componentContext = computed(() => {
        const document = this.prop.document(), object = this.prop.selectedObject();
        return document && object ? JSON.stringify([document.scope.generation,
            document.kind === 'source' ? document.draft.draft_id : document.root, object.key]) : '';
    });
    protected readonly audioScope = computed<AudioAuditionScope | null>(() => {
        const selected = this.prop.selectedObject();
        const preview = this.preview.currentState();
        const snapshot = this.editor.snapshot();
        if (!selected || !preview || preview.selection !== selected.key || !this.preview.ready() ||
            !snapshot || snapshot.mode !== 'edit' || snapshot.transaction) return null;
        return {owner: {kind: 'prop', preview_token: preview.token, key: selected.key}, generation: this.assetGeneration(),
            nativeGeneration: preview.workspace_generation, revision: snapshot.revision,
            contentRevision: this.prop.draft()?.draft_revision ?? snapshot.scene_revision};
    });
    protected readonly parentName = computed(() => {
        const key = this.prop.selectedObject()?.parent;
        return this.prop.document()?.objects.find(object => object.key === key)?.name ?? 'Prop root';
    });
    private readonly nestedTarget = signal<{readonly draftId: string; readonly key: EntityKey} | null>(null);
    protected readonly nestedParent = computed(() => {
        const target = this.nestedTarget();
        if (!target || this.prop.draft()?.draft_id !== target.draftId) return null;
        return this.prop.document()?.objects.find(object => object.key === target.key) ?? null;
    });
    protected readonly nestedOuterSlots = computed(() => Object.keys(this.prop.draft()?.prefab.reference_slots ?? {}));
    protected readonly placementEditable = computed<PropWorkspaceObject | null>(() => {
        const placement = this.prop.selectedPlacement();
        return placement ? {
            key: `placement:${placement.id}`, name: placement.name, parent: placement.parent,
            transform: placement.local, components: [], level: 1,
        } : null;
    });
    protected readonly placementsByParent = computed(() => {
        const children = new Map<EntityKey, NestedPropPlacement[]>();
        for (const placement of this.prop.document()?.placements ?? []) {
            const siblings = children.get(placement.parent);
            if (siblings) siblings.push(placement);
            else children.set(placement.parent, [placement]);
        }
        return children;
    });
    protected readonly placementSource = computed(() => {
        const placement = this.prop.selectedPlacement();
        return this.prop.draft()?.prefab.composition?.pins.find(pin => placement &&
            pin.version.asset_id === placement.target.asset_id && pin.version.fingerprint === placement.target.fingerprint);
    });
    protected readonly placementAsset = computed(() => {
        const assetId = this.prop.selectedPlacement()?.target.asset_id;
        return assetId ? this.prop.assets().find(asset => asset.kind === 'prefab' && asset.asset_id === assetId) : undefined;
    });
    protected readonly newerFingerprint = computed(() => {
        const current = this.placementAsset()?.fingerprint;
        const placed = this.prop.selectedPlacement()?.target.fingerprint;
        return current && placed && current !== placed ? current : null;
    });
    private readonly refreshTarget = signal<PlacementRefresh | null>(null);
    protected readonly placementRefresh = computed(() => {
        const review = this.refreshTarget();
        const placement = this.prop.selectedPlacement();
        return review && this.prop.draft()?.draft_id === review.draftId && placement?.id === review.placementId &&
            placement.target.fingerprint === review.previous && this.newerFingerprint() === review.next ? review : null;
    });
    protected readonly canRefreshPlacement = computed(() => {
        const refresh = this.placementRefresh();
        const reviewed = this.prop.nestedReview();
        return !!refresh && this.prop.canEditDraft() && !this.prop.nestedReviewPending() &&
            reviewed?.asset_id === this.placementAsset()?.asset_id && reviewed?.fingerprint === refresh.next;
    });
    protected readonly placementBindings = computed(() => {
        const byKey = new Map(this.prop.document()?.objects.map(object => [object.key, object.name]) ?? []);
        return Object.entries(this.prop.selectedPlacement()?.bindings ?? {}).map(([slot, binding]) => ({
            slot, target: binding.kind === 'slot' ? `External slot · ${binding.name}` :
                byKey.get(binding.key) ?? binding.key,
        }));
    });
    private readonly heading = viewChild<ElementRef<HTMLElement>>('heading');
    private readonly inspector = viewChild<ElementRef<HTMLElement>>('inspector');

    focusInspector(): void {
        this.inspector()?.nativeElement.focus({preventScroll: true});
    }

    protected showSourceInAssets(sourceId: string): void {
        const snapshot = this.editor.snapshot();
        if (!snapshot || snapshot.mode !== 'edit') return;
        this.propAssets?.reveal({sourceId, workspaceGeneration: this.editor.workspaceGeneration(),
            sceneId: snapshot.active_scene_id});
    }

    protected selectPreviewEnvironment(select: HTMLSelectElement): void {
        const selected = select.value;
        select.value = this.preview.environment();
        if (selected === 'neutral' || selected === 'scene') void this.preview.setEnvironment(selected);
    }

    protected selectPreviewShading(select: HTMLSelectElement): void {
        const shading = select.value;
        const display = this.preview.display();
        select.value = display.shading;
        if (shading === 'lit' || shading === 'unlit' || shading === 'wireframe') {
            void this.preview.setDisplay({...display, shading});
        }
    }

    protected togglePreviewVertices(): void {
        const display = this.preview.display();
        void this.preview.setDisplay({...display, showVertices: !display.showVertices});
    }

    protected togglePreviewNormalDetail(): void {
        const display = this.preview.display();
        void this.preview.setDisplay({...display, showNormalDetail: !display.showNormalDetail});
    }

    constructor() {
        afterNextRender(() => this.heading()?.nativeElement.focus({preventScroll: true}));
    }

    protected componentLabel(component: ComponentRecord): string {
        return component.data.kind.replaceAll('_', ' ');
    }

    protected beginNested(): void {
        const draft = this.prop.draft(), object = this.prop.selectedObject();
        if (!draft || draft.variant || !object || !this.prop.canEditDraft()) return;
        this.cancelPlacementRefresh();
        this.nestedTarget.set({draftId: draft.draft_id, key: object.key});
    }

    protected endNested(): void {
        this.nestedTarget.set(null);
        this.prop.clearNestedReview();
    }

    protected async placeNested(placement: NestedPropPlacementRequest): Promise<void> {
        if (this.nestedParent()?.key === placement.parent && await this.prop.addNested(placement)) this.endNested();
    }

    protected mayReorder(offset: -1 | 1): boolean {
        const item = this.prop.selectedPlacement();
        if (!item || !this.prop.canEditDraft()) return false;
        const siblings = this.placementsByParent().get(item.parent) ?? [];
        return !!siblings[siblings.findIndex(sibling => sibling.id === item.id) + offset];
    }

    protected async openSelectedSource(): Promise<void> {
        const asset = this.placementAsset();
        if (asset && await this.prop.openNestedSource(asset)) {
            this.nestedTarget.set(null);
            this.refreshTarget.set(null);
            this.focusHeading();
        }
    }

    protected async backTo(index: number): Promise<void> {
        if (await this.prop.backTo(index)) {
            this.nestedTarget.set(null);
            this.refreshTarget.set(null);
            const selectedPlacement = this.prop.selectedPlacement()?.id;
            if (selectedPlacement) {
                afterNextRender(() => {
                    const heading = this.heading()?.nativeElement;
                    const button = [...(heading?.closest('.prop-document')?.querySelectorAll<HTMLButtonElement>(
                        '[data-prop-placement]') ?? [])].find(candidate => candidate.dataset['propPlacement'] === selectedPlacement);
                    (button ?? heading)?.focus({preventScroll: true});
                }, {injector: this.injector});
            } else this.focusHeading();
        }
    }

    protected reviewPlacementRefresh(): void {
        const draft = this.prop.draft();
        const placement = this.prop.selectedPlacement();
        const fingerprint = this.newerFingerprint();
        if (!draft || !placement || !fingerprint) return;
        this.nestedTarget.set(null);
        this.refreshTarget.set({draftId: draft.draft_id, placementId: placement.id, previous: placement.target.fingerprint, next: fingerprint});
        void this.prop.reviewNested(placement.target.asset_id, fingerprint);
    }

    protected cancelPlacementRefresh(): void {
        this.refreshTarget.set(null);
        this.prop.clearNestedReview();
    }

    protected async refreshPlacement(): Promise<void> {
        const request = this.placementRefresh();
        if (request && this.canRefreshPlacement() &&
            await this.prop.refreshNested(request.placementId, request.previous, request.next)) this.refreshTarget.set(null);
    }

    private focusHeading(): void {
        afterNextRender(() => this.heading()?.nativeElement.focus({preventScroll: true}), {injector: this.injector});
    }
}
