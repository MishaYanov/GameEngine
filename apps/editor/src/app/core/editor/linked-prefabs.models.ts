import type { ComponentRecord } from './editor-components';
import type {EditorSnapshot, EntityKey, Transform, Vec3} from './editor.models';

/** The fields used for reference navigation from an authored linked instance root. */
export interface LinkedPrefabReferenceView {
    readonly source: { readonly source_id: string; readonly path: string; readonly prefab?: PrefabSourceDocument };
    readonly bindings: Readonly<Record<string, EntityKey>>;
}

export interface PrefabSourceEntity {
	readonly key: string;
	readonly name: string;
	readonly transform: Transform;
	readonly active?: boolean;
	readonly parent?: string | null;
	readonly components: readonly ComponentRecord[];
}

export const PREFAB_SCHEMA_VERSION = 1;

export interface PrefabSourceDocument {
	readonly schema_version: typeof PREFAB_SCHEMA_VERSION;
	readonly entities: readonly PrefabSourceEntity[];
	readonly gameplay: null;
	readonly reference_slots: Readonly<Record<string, string>>;
	readonly composition?: NestedPropComposition;
}

export interface PinnedPropVersion {
    readonly asset_id: string;
    readonly fingerprint: string;
}

export type NestedPropBinding =
    | {readonly kind: 'object'; readonly key: EntityKey}
    | {readonly kind: 'slot'; readonly name: string};

export interface NestedPropPlacement {
    readonly id: string;
    readonly name: string;
    readonly target: PinnedPropVersion;
    readonly parent: EntityKey;
    readonly local: Transform;
    readonly bindings?: Readonly<Record<string, NestedPropBinding>>;
}

export interface NestedPropPin {
    readonly version: PinnedPropVersion;
    readonly path: string;
    /** Pinned scene metadata round-trips to the native validator unchanged. */
    readonly entities: readonly unknown[];
    readonly reference_slots?: Readonly<Record<string, string>>;
    readonly placements?: readonly NestedPropPlacement[];
}

export interface NestedPropComposition {
    readonly placements: readonly NestedPropPlacement[];
    readonly pins: readonly NestedPropPin[];
}

export interface NestedPropSource extends PinnedPropVersion {
    readonly slots: readonly string[];
}

export interface NestedPropPlacementRequest extends PinnedPropVersion {
    readonly name: string;
    readonly parent: EntityKey;
    readonly local: Transform;
    readonly bindings: Readonly<Record<string, NestedPropBinding>>;
}

export interface PrefabSourceDraft {
	readonly draft_id: string;
	readonly workspace_generation: number;
	readonly revision: number;
	readonly path: string;
	readonly asset_id: string;
	readonly fingerprint: string;
	readonly prefab: PrefabSourceDocument;
	readonly draft_revision?: number;
	readonly dirty?: boolean;
	readonly can_undo?: boolean;
	readonly can_redo?: boolean;
	readonly variant?: PrefabVariantMetadata;
}

export type PropDraftEdit =
    | { readonly type: 'apply'; readonly prefab: PrefabSourceDocument }
    | { readonly type: 'set_variant_override'; readonly target: PrefabVariantOverrideTarget; readonly value: LinkedPrefabValue }
    | { readonly type: 'revert_variant_override'; readonly target: PrefabVariantOverrideTarget }
    | { readonly type: 'variant_add_child'; readonly parent: EntityKey; readonly name: string }
    | { readonly type: 'variant_remove_subtree' | 'variant_restore_subtree'; readonly source_entity: EntityKey }
    | { readonly type: 'variant_put_component'; readonly source_entity: EntityKey; readonly component: ComponentRecord }
    | { readonly type: 'variant_remove_component' | 'variant_revert_component'; readonly source_entity: EntityKey;
        readonly component_id: string }
    | { readonly type: 'resolve_variant_conflict'; readonly target: VariantRecoveryTarget;
        readonly replacement: VariantRecoveryDestination | null }
    | { readonly type: 'undo' | 'redo' | 'discard' };

export interface PrefabSourceValidation {
	readonly draft_id: string;
	readonly entity_count: number;
	readonly bytes: number;
}

export interface PrefabSourceSave {
	readonly draft: PrefabSourceDraft;
	readonly snapshot: EditorSnapshot;
}

export type PropAddress =
    | { readonly kind: 'object'; readonly placement_path: readonly string[]; readonly source_entity: EntityKey }
    | { readonly kind: 'placement'; readonly placement_path: readonly string[] };

export interface LinkedPropAddress {
    readonly root_key: EntityKey;
    readonly entity_key: EntityKey;
    readonly scene_id: string;
    readonly address: PropAddress;
}

export function readLinkedPropAddress(value: unknown): LinkedPropAddress | null {
    if (value === null) return null;
    if (!isRecord(value) || !nonemptyString(value['root_key']) || !nonemptyString(value['entity_key']) ||
        !nonemptyString(value['scene_id']) || !isRecord(value['address'])) {
        throw new Error('The linked Prop subject response is invalid.');
    }
    const address = value['address'];
    const path: unknown = address['placement_path'];
    if (!Array.isArray(path) || !path.every(nonemptyString)) throw new Error('The linked Prop placement path is invalid.');
    const kind = address['kind'];
    const header = {root_key: value['root_key'], entity_key: value['entity_key'], scene_id: value['scene_id']};
    if (kind === 'object' && nonemptyString(address['source_entity'])) {
        return {...header, address: {kind, placement_path: path, source_entity: address['source_entity']}};
    }
    if (kind === 'placement' && path.length > 0) return {...header, address: {kind, placement_path: path}};
    throw new Error('The linked Prop address is invalid.');
}

function isRecord(value: unknown): value is Record<string, unknown> {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function nonemptyString(value: unknown): value is string {
    return typeof value === 'string' && value.length > 0;
}

export type LinkedPrefabPropertyKind =
    | 'name'
    | 'presence'
    | 'transform_position'
    | 'transform_rotation'
    | 'transform_scale'
    | 'mesh_renderer'
    | 'collider'
    | 'character_controller'
    | 'animation'
    | 'particle_emitter'
    | 'light'
    | 'native_behavior'
    | 'script';

export type LinkedPrefabProperty =
    | { readonly kind: Exclude<LinkedPrefabPropertyKind, 'native_behavior' | 'script'> }
    | { readonly kind: 'native_behavior' | 'script'; readonly component_id: string };

export interface LinkedPrefabOverrideTarget {
    readonly source_entity: EntityKey;
    readonly property: LinkedPrefabProperty;
}

const variantComponentKinds = [
    'mesh_renderer', 'collider', 'character_controller', 'animation', 'particle_emitter', 'light',
] as const;
export type PrefabVariantComponentKind = (typeof variantComponentKinds)[number];
export type PrefabVariantPropertyKind =
    'name' | 'transform_position' | 'transform_rotation' | 'transform_scale' | PrefabVariantComponentKind;

export function isVariantComponentKind(kind: string): kind is PrefabVariantComponentKind {
    return variantComponentKinds.some(supported => supported === kind);
}

export interface PrefabVariantOverrideTarget {
    readonly source_entity: EntityKey;
    readonly property: {readonly kind: PrefabVariantPropertyKind};
}

export interface PrefabVariantOverride {
    readonly target: PrefabVariantOverrideTarget;
    readonly value: LinkedPrefabValue;
}

export interface PrefabVariantComponentChange {
    readonly source_entity: EntityKey;
    readonly component_id: string;
    readonly value: ComponentRecord | null;
}

export type VariantRecoveryTarget =
    | {readonly kind: 'property'; readonly target: PrefabVariantOverrideTarget}
    | {readonly kind: 'component'; readonly source_entity: EntityKey; readonly component_id: string}
    | {readonly kind: 'added_child' | 'removed_child'; readonly source_entity: EntityKey};

export interface VariantRecoveryDestination {
    readonly source_entity: EntityKey;
    readonly component_id?: string;
}

export interface VariantRecovery {
    readonly target: VariantRecoveryTarget;
    readonly reason: string;
    readonly choices: readonly {readonly label: string; readonly destination: VariantRecoveryDestination}[];
}

export interface RemovedVariantChild {
    readonly key: EntityKey;
    readonly name: string;
    readonly parent: EntityKey | null;
}

export interface PrefabVariantMetadata {
    readonly base_asset_id: string;
    readonly base_fingerprint: string;
    readonly base_path: string;
    readonly overrides: readonly PrefabVariantOverride[];
    readonly recovery?: VariantRecovery;
    readonly structure?: {
        readonly added_entities?: readonly Pick<PrefabSourceEntity, 'key'>[];
        readonly removed_entities?: readonly EntityKey[];
        readonly components?: readonly PrefabVariantComponentChange[];
    };
    readonly removed_children?: readonly RemovedVariantChild[];
    readonly removed_components?: readonly {
        readonly source_entity: EntityKey;
        readonly component_id: string;
        readonly kind: ComponentRecord['data']['kind'];
    }[];
}

export interface LinkedPrefabOverride {
    readonly target: LinkedPrefabOverrideTarget;
    readonly address: PropAddress;
    readonly can_apply_to_root_source: boolean;
    readonly base: LinkedPrefabValue;
    readonly value: LinkedPrefabValue;
}

export interface LinkedPrefabOverrideReview {
    readonly target: LinkedPrefabOverrideTarget;
    readonly address: PropAddress;
    readonly base: LinkedPrefabValue;
    readonly local: LinkedPrefabValue;
    readonly incoming: LinkedPrefabValue | null;
    readonly conflict: boolean;
}

export type LinkedPrefabConflictChoice = 'keep_local' | 'use_source';

export interface LinkedPrefabOverrideResolution {
    readonly address: PropAddress;
    readonly property: LinkedPrefabProperty;
    readonly resolution: LinkedPrefabConflictChoice;
}

export type LinkedPrefabValue =
	| { readonly kind: 'name'; readonly value: string }
	| { readonly kind: 'presence'; readonly value: boolean }
	| { readonly kind: 'vector'; readonly value: Vec3 }
	| { readonly kind: 'component'; readonly value: ComponentRecord | null };

export interface LinkedPrefabStatus {
	readonly root_key: string;
	readonly source_id: string;
	readonly source_path: string;
	readonly source_fingerprint: string;
	readonly source_changed: boolean;
	readonly source_error: string | null;
    readonly direct_placements?: number;
	readonly bindings: Readonly<Record<string, string>>;
	readonly overrides: readonly LinkedPrefabOverride[];
}

export interface LinkedPrefabRecoveryReview {
    readonly root_key: EntityKey;
    readonly prior_source_id: string;
    readonly prior_path: string;
    readonly prior_fingerprint: string;
    readonly source_id: string;
    readonly source_path: string;
    readonly source_fingerprint: string;
    readonly member_count: number;
    readonly binding_count: number;
    readonly override_count: number;
}
