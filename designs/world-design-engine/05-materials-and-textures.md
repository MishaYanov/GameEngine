# 05. PBR materials and texture quality

**Status** · Native material, filtering, and embedded GLB texture replacement passed. Matched frame timing is pending. This milestone establishes the material inputs for [lighting and exposure](06-lighting-and-exposure.md). See the [evidence](../../project-status/tasks/world-design-engine.md) and [qualification workflow](qualification.md).

## Existing path

The glTF importer reads base-color maps, normal maps, alpha masks, and some emissive factors. The current material shader uses those inputs with the existing light response. The scene material override owns base-color tint and can retain a source Material Graph. Texture uploads use one mip level and distinguish linear material sampling from nearest-filtered pixel sampling. The asset manager deduplicates color-space-aware uploads by image content and tracks their bytes. Export walks catalog-backed dependencies and copies validated assets.

[Scene material override](../../crates/engine-core/src/scene_data.rs) · [glTF primitive import](../../crates/runtime/src/assets/gltf_loader/mesh.rs) · [Material bindings](../../crates/renderer/src/vulkan/material.rs) · [Upload accounting](../../crates/runtime/src/assets/asset_manager/upload.rs) · [Compiler dependencies](../../compiler/src/dependencies.rs)

## Authored and runtime contracts

Extend the existing material override with optional PBR settings. Selecting the PBR mode uses the primitive's imported glTF material as its source and allows the author to override metallic and roughness factors. Base tint, alpha cutoff, and sidedness retain their meanings. One optional weathering layer supplies base-color, metallic, and roughness factors and a linear mask referencing a catalog Texture asset. Reuse the existing binary texture import and fingerprint validation for the mask. The mask uses the primary color UV set and a scalar blend strength. An omitted layer contributes zero weight. Validate finite authored factors in the range 0 to 1 and report missing or incompatible UV or texture references at the material edit and export boundaries.

Use glTF defaults for factors and absent textures. Decode base color and emissive RGB as sRGB. Use linear data for tangent normals, roughness in G, metallic in B, and occlusion in R. Apply occlusion to indirect lighting and add emission to outgoing radiance. Support opaque and masked PBR primitives in this milestone. Use the existing independent normal UVs. Other PBR semantic maps must use the primary color UV set in the first delivery. Report an unsupported UV set or alpha mode when an author opts in. Legacy materials use the existing shader and asset settings through the omitted-PBR default.

[Khronos glTF material model](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#metallic-roughness-material)

## Implementation steps

1. Add the authored settings, round-trip serialization, and typed Editor fields to the existing material editor and command path. Load any imported PBR descriptors through the existing contained glTF resource resolver. Check accessor and image ranges before reading or allocating. Extend compiler dependency discovery to include a used weathering mask by Asset ID and validate that the catalog entry resolves to the expected kind and fingerprint.
2. Extend the renderer material resource and shader interface. Evaluate direct light with a GGX microfacet distribution, Smith masking and shadowing, Schlick Fresnel, and energy-weighted diffuse. Floor the effective shader roughness at 0.045 for numerical stability while preserving a stored zero. Blend the authored weathering layer using the sampled mask times strength before shading. Preserve the masked depth and shadow silhouette. Route material selection through both native hosts' shared scene path with per-primitive materials and per-entity overrides resolved into reusable bindings before draw submission.
3. Generate deterministic RGBA8 mip chains from stored image content. Downsample sRGB color in linear light, average linear data channels directly, and renormalize averaged tangent normals with neutral normal fallback. Include odd-sized source edges with area-weighted averaging. Calculate levels with Vulkan mip extents down to 1×1. Bind linear interpolation between levels for PBR material sampling. Keep one level for the existing pixel and legacy material paths.
4. Reserve all mip bytes, upload buffers, and descriptors through existing checked limits before building or allocating the chain. Key cached textures by dimensions, content digest, color and mip recipe, and sampler settings. Reuse completed resources across compatible primitives. Reimport builds a validated candidate and publishes it through the existing asset replacement flow. Retirement uses existing frame lifetimes.

## Verification

- Cover omitted settings, legacy graph round-tripping, glTF factor defaults, channel conversion, odd mip extents, and normal renormalization in focused tests. Exercise invalid inputs and budget failures without publishing partial material changes.
- Author a reference grid with dielectric and metallic rows, matte and gloss swatches, colored emission, mask cutouts, and a weathering gradient. Verify distinguishable swatches and matching masked depth and shadows in the native Editor and packaged Player.
- Capture a patterned surface along a reproducible near-to-far route. Verify improved minification against base-level sampling, correct legacy normal-map and pixel-art baselines, and equivalent independently exported frames within documented tolerances.
- Reimport a shared texture while two objects use it. Verify stable asset identity, correct candidate publication, and retirement of old resources after frame use ends. Record committed texture bytes, upload time, descriptors, and GPU frame time for matched Release runs.
