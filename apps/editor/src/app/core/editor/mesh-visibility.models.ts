/** Serialized project settings mirror engine_core::visibility. */
export interface VisibilityMesh {
    readonly model: string;
    readonly mesh: string;
}

export interface MeshLodVariant {
    readonly source: VisibilityMesh;
    readonly below_height_px: number;
}

export interface MeshLodChain {
    readonly base: VisibilityMesh;
    readonly variants: readonly MeshLodVariant[];
}

export interface MeshVisibilitySettings {
    readonly mesh_lods?: readonly MeshLodChain[];
    readonly occluders?: readonly VisibilityMesh[];
}
