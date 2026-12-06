# 11 · Render visibility and mesh detail levels

**Status** · Editor authoring, installed Player parity, and matched Vulkan timings passed. Requires [05 · Materials and textures](05-materials-and-textures.md). [Roadmap](README.md) · [Qualification](qualification.md)

## Current engine

Runtime prepares camera and directional-shadow frusta independently, selects legacy detail and proxy pairs by distance, and hides generated canopy proxies when their cells are resident. The Vulkan draw planner batches compatible opaque static instances. Existing scene and asset limits apply before submission. [Visibility preparation](../../crates/runtime/src/scene/render.rs) · [World LOD and canopy rules](../../crates/engine-core/src/project/world_regions.rs) · [Vulkan batching](../../crates/renderer/src/vulkan/frame/draw_plan.rs)

## Design

- Add optional project-owned mesh LOD chains keyed by the stable base model asset and mesh ID. A chain has its existing full-detail mesh followed by up to three cataloged static mesh variants and strictly descending projected-height thresholds. The runtime measures projected bounds using the active camera and viewport. Use a 10% band around each threshold to keep selection stable. Keep selection state per viewport, keyed by scene generation and entity identity. Clear it when the lens, scene topology, or mesh dependency changes.
- Use the full-detail bounds for selection and camera frustum checks, and retain the original mesh's collision and authoring identity. Leave the shadow pass on full-detail geometry when the camera uses a variant. Skip LOD for skinned meshes and preserve existing world proxy and canopy decisions. Keep the full-detail mesh ready so a variant that cannot be prepared has an immediate render fallback. The compiler validates and copies every authored variant, and save or reimport reports any broken stable reference.
- Add optional conservative camera occlusion for static opaque geometry. The author marks eligible occluder meshes, and Runtime uses capped triangle data from their actual opaque surfaces. A low-resolution depth grid marks a cell covered only when one valid projected triangle fully covers it. For each covered cell, store a conservative far depth for that triangle. Reject a candidate only when every grid cell touched by its projected full-detail bounds is covered and its nearest bound is behind those cells with an epsilon margin. Uncertain projection, clipping, or budget exhaustion keeps candidates visible. Selected Editor objects retain their comparison overlay and picking behavior.
- Build a coarse bounds index for static candidates and occluders on scene changes. Keep moving and overlapping entries on the conservative query path. Bound triangles, grid dimensions, and candidate work per view. Reuse buffers across frames. Present the existing and new visibility counts together in the native profile so both application hosts report the same stage metrics. [Asset references](../../crates/engine-core/src/asset_catalog.rs) · [Compiler preflight](../../compiler/src/preflight.rs) · [CPU mesh data](../../crates/runtime/src/assets/mesh_data.rs)

## Implementation

1. Add chain and occluder fields to authored data and the normal Editor asset workflow. Validate stable references, threshold order, static mesh eligibility, and reference bounds. Resolve variant dependencies through the catalog and export closure.
2. Add viewport-local selection to runtime view preparation, leaving existing instancing and shadow submission intact. Validate LOD transitions and keep legacy examples as regressions.
3. Add the bounded static bounds index and conservative occlusion pass. Surface full-detail, LOD, frustum, and occlusion diagnostics. Provide independent toggles for matched captures in Editor Play and Player.

## Acceptance

- Test threshold boundaries, hysteresis, resize and lens changes, stale selection state, invalid or missing variants, legacy proxies, and view-independent collision. Test out-of-bounds and clipped occluders, partial tile coverage, thin openings, camera crossing, and fallback when budgets are reached.
- Save and reopen a multi-LOD asset in a fresh project, then export and replay a matched route past it. Compare against full-detail and occlusion-disabled captures. Check the shadow and collision outcome and verify that the camera pass never omits a reference-visible object. Confirm opaque instances still share draw batches.
- Measure visibility CPU time, draws, triangles, GPU time, and retained variant or occluder bytes with each feature toggled on the same fixture. Require reduced submitted work on the occlusion fixture. Review checked mesh indices and buffer sizes, finite projection values, bounded work, and fallback on failure. [Performance baseline](../../docs/performance-baseline.md)
