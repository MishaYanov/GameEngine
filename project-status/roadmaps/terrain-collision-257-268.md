# Terrain collision · Milestones 257–268

**Status** · Designed on November 29, 2026. Implementation starts with Milestone 257.

Castle Offense showed both kinds of terrain collision error. A jump over either south bridge rail can land about
9.7–9.8 m below the visible rim. Moving the jump roughly 1 m toward the ravine can leave the player standing about
3 m above visible ground. The temporary repair beneath the castle's south shelf covers three other verified gaps.
Rain A/B replays reached identical player and camera positions. The remaining bridge bug comes from using large flat
collision boxes to approximate a steep, continuous terrain mesh. The failing poses and before/after comparison live in
`shoulder-specialist-sprints.json`, `shoulder-specialist-rail-out.json`, and `shelf-grounding-verification.json` in the
local Castle evidence folder.

Bake a **heightfield**, a grid of heights with the same triangles as the rendered terrain. Keep the bridge deck, rails,
stairs, walls, and interior floors as authored colliders. A heightfield provides one ground surface for each horizontal
position. The same position can still have a separate bridge deck above that surface. Editor Play, Headless, and Player
will load the same baked asset and use the same fixed-step collision queries. Visual LOD can change independently.

**Delivery** · Milestones 257–263 build the engine path. Milestones 264–266 make it authorable and prove it near the Castle
Offense bridge. Milestones 267–268 cover the wider valley, streaming, and shipping. Code blocks sketch contracts for
implementation. Paths marked **new** are proposed.

## 257. Capture the failure in a small repeatable level

**Files** · [Headless replay tests](../../apps/headless/tests/) and **new**
`apps/headless/tests/terrain_collision_replay.rs`, **new** `tests/fixtures/terrain-collision/`.

1. Generate a tiny indexed grid with a flat approach, a shallow slope, a steep lip, and a lower bank. Give it the same
   flat-box approximation failure as Castle Offense. Add a separate deck and one low stair.
2. Record the actual hero's position, collider bottom, grounded state, support entity, and maximum visible-ground
   mismatch along each route. Use the current 60 Hz input replay. Add structured test output if camera position alone
   is insufficient.
3. Replay both Castle rail jumps from x=94, hero center y=18.901, z=-47.10. Settle 8 ticks, strafe 24, strafe with Space
   35, then release for 110. Repeat at z=-48.15. Record ordinary bridge/gate walking, real cliff descent, and
   under-deck clearance as baselines. Keep external Castle assets and evidence on D:.

~~~text
route                 start z    existing failure
rail jump, east/west  -47.10     feet below the rendered rim
rail jump, east/west  -48.15     feet suspended above the ravine
~~~

**Done when** · The old engine reproduces both errors with the expected direction. The synthetic inputs and assertions are
checked into the test suite. Run them from a clean checkout without the Castle asset packs.

**Resources** · [Existing replay runner](../../apps/headless/src/replay.rs) · [Collision API tests](../../crates/engine-core/tests/collision_world_api.rs) · [Local Castle replay evidence](<D:/Builds/qa/Castle Grounding>)

## 258. Define a versioned terrain collision asset

**Files** · [Asset kinds](../../crates/engine-core/src/asset_catalog.rs), [collider data](../../crates/engine-core/src/collider.rs),
**new** `crates/engine-core/src/collision/heightfield.rs`.

1. Register an asset kind and optional static collider reference by asset ID. Start with an axis-aligned static root.
   Support translation and positive XYZ scale. Validate the effective transform on bake, load, and authoring changes.
2. Store dimensions, XZ origin and spacing, finite local heights, per-cell triangle presence and diagonal, and source
   provenance. Include model asset/mesh identity, a digest of the render geometry used by the bake, the selected
   submeshes, format version, and bake bounds. Use one shared reader/writer with explicit byte and cell limits. Check
   multiplication and declared lengths before allocating.
3. Reuse collision layers and masks. Validate unsupported sensor or moving-body configurations explicitly in v1.
   Preserve loading and serialization of existing sphere and box scenes.

~~~rust
struct HeightfieldHeader {
    version: u16,
    cells: [u32; 2],
    origin_xz: [f32; 2],
    spacing_xz: [f32; 2],
    source_geometry_digest: [u8; 32],
}
// Height samples are vertex-major by grid row. Cell bits identify the diagonal and present triangles.
~~~

**Done when** · Round trips preserve samples, triangle bits, and provenance. Malformed dimensions, trailing bytes,
nonfinite values, unsupported transforms, and wrong catalog kinds produce asset-scoped errors.

**Resources** · [Godot HeightMapShape3D](https://docs.godotengine.org/en/stable/classes/class_heightmapshape3d.html) · [Unity Terrain Colliders](https://docs.unity.com/en-us/engine/6000.0/manual/physics-section/physics-overview/collision-section/collider-shapes/terrain-colliders/introduction)

## 259. Bake from the rendered terrain triangles

**Files** · [glTF mesh reader](../../crates/runtime/src/assets/gltf_loader/mesh.rs), **new**
`crates/runtime/src/assets/project_assets/terrain_collision.rs`, **new** `crates/runtime/tests/terrain_collision_api.rs`.

1. Read the selected render mesh's indexed triangles and geometry transforms through the existing importer. Castle's
   terrain has a 281 × 281 vertex grid. Its material primitives share positions. Merge grid vertices with identical
   heights, retaining the union of valid triangles across materials. Treat winding as a source validation check and normalize
   baked normals to face upwards.
2. Map triangles onto the regular grid, preserving each actual diagonal, and mark absent triangles as holes. Reject
   conflicting duplicate heights, overlapping planes, unsupported grid topology, and geometry outside the allowed
   input budget. Keep bake bounds aligned to grid edges so a pilot can replace a small part of the terrain.
3. Generate stable bytes for the same inputs. Compare the baked height and normal to each corresponding render
   triangle using its barycentric weights. Stage the new asset before offering to attach it.

~~~rust
let cell = bake.cell_from_render_indices(grid, triangle_indices)?;
cell.record_triangle(winding, grid_diagonal)?;
assert!((baked_height - rendered_triangle_height).abs() <= 0.005);
~~~

**Done when** · Tests cover both diagonals, holes, two material primitives, crop edges, and repeatable hashes. The bake
reports unsupported overhang geometry with an actionable error. At unit scale, known terrain samples match within
5 mm. Test an additional world-space tolerance at any authored scale used by the pilot.

**Resources** · [glTF mesh primitives](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html#meshes) · [Existing contained asset transactions](../../crates/runtime/src/assets/project_assets/sky_panorama.rs)

## 260. Load and export exactly the same collision asset

**Files** · **new** `crates/bridge/src/terrain_collision_asset.rs`, [EngineBuilder](../../crates/engine-core/src/engine.rs),
[scene dependencies](../../crates/bridge/src/scene_dependencies.rs), [compiler preflight](../../compiler/src/preflight.rs),
[export dependencies](../../compiler/src/dependencies.rs).

1. Resolve and validate the terrain asset once during CPU scene preparation, including cross-checking its source geometry
   digest. Hash the canonical positions and topology so material-only edits do not invalidate a collision bake. Share immutable data with the Play simulation. Reuse the same bridge resolver in the
   [Editor host](../../apps/editor-host/src-tauri/src/editor/documents.rs), [Player](../../apps/game/src/scene_documents.rs),
   and [Headless](../../apps/headless/src/replay.rs).
2. Include the terrain collision asset in the existing catalog and export dependency closure, including scene regions
   and supported linked content. Test exported loading from a separate working directory with no source checkout.
3. Report missing and stale bakes in [Scene Verification](../../apps/editor-host/src-tauri/src/commands/editor/scene_verification.rs).
   A bad required collider blocks Play or export with the entity and asset named in the error. Keep the current scene
   active when preparing the next scene fails.

~~~rust
let terrain = resolver.prepare_for_scene(&scene, &catalog)?;
let prepared = scene_preparation.with_static_terrain(terrain);
~~~

**Done when** · A prepared fixture produces the same terrain asset digest on all three entry points. Reopening old scenes
with no terrain asset works. A corrupted, stale, missing, or wrong-kind asset fails in preparation and export.

**Resources** · [Prepared scenes](../../crates/engine-core/src/game_session.rs) · [Compiler catalog handling](../../compiler/src/dependencies/catalog.rs)

## 261. Add bounded casts against terrain

**Files** · [Collision world](../../crates/engine-core/src/collision.rs), [body casts](../../crates/engine-core/src/collision/movement.rs),
[geometry](../../crates/engine-core/src/collision/geometry.rs), **new** `crates/engine-core/src/collision/heightfield/query.rs`.

1. Broad-phase by tile bounds, sweep the body footprint through intersected grid cells, then test their triangles for
   time of impact. Test terrain from the top side and through steep faces from the blocking side. Choose shared-edge
   normals consistently to prevent a body snagging on the internal diagonal. Account for the radius/footprint in the cast.
2. Merge terrain and primitive contacts before advancing the body. Reuse the matrix and one shared work budget across
   all queries in a move. Resolve ties by collider identity, cell, and triangle. Keep contact normal direction
   consistent with the existing inward-facing movement convention.
3. Enforce bounds, finite deltas, and a defined failure on budget exhaustion. Keep the previous pose on error.

~~~rust
let blocker = earliest_stable_hit(
    cast_primitive_candidates(body, delta, budget)?,
    cast_terrain_candidates(body, delta, budget)?,
);
~~~

**Done when** · Test fast falls, uphill sweeps, diagonal crossings, thin seams, holes, a box above terrain, mask rejection,
and budget exhaustion. Contacts and the final pose repeat for the same action trace.

**Resources** · [Collision API tests](../../crates/engine-core/tests/collision_world_api.rs) · [Rapier scene queries](https://rapier.rs/docs/user_guides/rust/scene_queries/)

## 262. Ground the character on walkable slopes

**Files** · [Character settings](../../crates/engine-core/src/character_controller.rs),
[character motion](../../crates/engine-core/src/character_controller/motion.rs),
[character tests](../../crates/engine-core/tests/character_controller_api/).

1. Replace the flat-only support gate with classification by contact shape, footprint overlap, and walkable slope
   normal. Keep the existing aligned-box floor and stair behavior. Define a tunable terrain slope limit with a pilot
   default of 45°. Compare using a cosine. Steep triangles block forward climbing and allow sliding/downward motion.
2. Snap downhill only within a bounded probe while descending or continuing grounded travel. Keep separate rules for
   an actual landing and for a downhill snap. A jump leaves support immediately. Preserve coyote time, jump buffering,
   region clamps, ceiling contacts, and the existing step-height limit.
3. Validate spawn clearance for the pilot and test sleeping or restarting on a slope. Keep under-bridge movement and
   terrain below the deck distinct.

~~~rust
let walkable = (-hit.normal[1]) >= settings.max_slope_radians.cos();
let may_snap = was_grounded && !jumped && velocity.y <= 0.0;
~~~

**Done when** · Walkable slopes ground the actor through an ascent, crest, and descent. A too-steep face blocks climbing
without sticky jumps. A real cliff exits ground contact, a stair still steps, and a covered deck remains the higher support.

**Resources** · [Rapier autostep and snap-to-ground](https://rapier.rs/docs/user_guides/rust/character_controller/) · [Existing support tests](../../crates/engine-core/tests/collision_world_api.rs)

## 263. Make query behavior consistent across systems

**Files** · [Collision queries](../../crates/engine-core/src/collision.rs), [projectile casts](../../crates/engine-core/src/collision/projectile.rs),
[foot placement](../../crates/engine-core/src/collision/foot_support.rs), [orbit camera](../../crates/engine-core/src/game_camera/orbit.rs),
[camera preview](../../crates/engine-core/src/camera_preview.rs).

1. Share prepared terrain across resting support, downward probes, and gameplay rays. Support camera obstruction,
   animated foot placement, and projectile sweeps using the same triangles and layer filters. Keep an explicit query
   support table in tests so switching a scene to terrain cannot silently drop collision from a system.
2. Pass prepared terrain to camera and preview paths that create separate collision views. Keep query budgets bounded
   and test an edge common to camera obstruction and player movement.
3. Terrain v1 participates as a solid surface and cannot be authored as a sensor. Keep existing primitive trigger
   shapes for enter and leave events. Leave the generic dynamic overlap API scoped to its current primitive pairs and
   cover terrain surface contacts through the dedicated casts. Keep rain shelter boxes in the particle system.

~~~text
query                 terrain behavior
player sweep          blocking hit, support classified by slope
ray / projectile      nearest permitted surface hit
foot placement        nearest walkable support in probe range
camera obstruction    bounded cast with existing exclusions
~~~

**Done when** · A ray, projectile, character probe, and obstruction cast agree on fixture geometry within their shape and
skin differences. Existing primitive triggers pass. An unsupported query or component configuration has a documented,
tested outcome before authoring ships.

**Resources** · [Godot heightfield limits](https://docs.godotengine.org/en/stable/classes/class_heightmapshape3d.html) · [Camera and terrain query entry points](../../crates/engine-core/src/collision.rs)

## 264. Author terrain collision from the Inspector

**Files** · [Collider Inspector](../../apps/editor/src/app/modules/editor/workspace/collider/), [asset commands](../../apps/editor-host/src-tauri/src/commands/editor/asset_authoring.rs),
[component definitions](../../crates/engine-core/src/components.rs), [Editor data contracts](../../apps/editor/src/app/core/editor/editor.models.ts).

1. Add **Bake Terrain Collision** for an eligible static grid mesh. Let an author choose the grid-aligned bounds and
   collision layer. Show bake status, source mesh, dimensions, and a clear reason when geometry is unsupported.
2. Support **Rebake**, **Disable**, and **Remove Collider**. Prepare and validate in the native host. Publish the replacement
   asset and attach its reference using the existing authoring transaction, revision, and project-generation checks.
   Keep the current valid attachment when a rebake fails or the user switches projects.
3. Keep attachment changes undoable. Preserve any previous baked version still referenced by an undo snapshot or other
   scene. Use the existing asset workflow for orphan cleanup.

~~~text
Terrain Collider
  Source       Valley Terrain
  Grid         64 × 48 cells
  Status       Up to date
  [Rebake]     [Disable]
~~~

**Done when** · In the Editor, bake, save, reopen, rebake after a geometry edit, and undo the attachment change. A cancelled
or stale job leaves the active project and asset catalog consistent.

**Resources** · [Unity Terrain Collider authoring](https://docs.unity3d.com/6000.0/Documentation/Manual/class-TerrainCollider.html) · [Current asset commands](../../apps/editor-host/src-tauri/src/commands/editor/asset_authoring.rs)

## 265. Show the collision surface in the Scene view

**Files** · [Viewport toolbar](../../apps/editor/src/app/modules/editor/workspace/viewport-toolbar/),
[viewport contract](../../crates/bridge/src/viewport.rs), [native collider visuals](../../apps/editor-host/src-tauri/src/collider_visuals.rs),
[overlay drawing](../../apps/editor-host/src-tauri/src/viewport_interaction/overlays.rs).

1. Extend **Colliders** with a **Terrain Collision** display for visible tiles. Use triangle edges from validated collision
   data. Distinguish walkable and steep triangles, holes, and selected architectural boxes. Depth-test the lines so
   distant terrain behind the castle does not obscure the current view.
2. Add a cursor probe that shows hit entity, surface height, and slope. Keep an editor-only line and tile budget.
   Draw complete nearby tiles first, and indicate when the preview reaches its limit.
3. Keep the overlay setting in Editor state. Inspect a slope with the rendered terrain and its collider both visible.
   Hide the overlay in exported builds.

~~~text
Valley Terrain | height 17.35 m | slope 31° | walkable
South Bridge Deck | height 18.00 m | box collider
~~~

**Done when** · The user can identify which collider supports the bridge and which supports the lower bank. A native
viewport test checks depth, edge and hole display, redraw after rebake, and the budget. A standalone capture shows
the authored game view.

**Resources** · [Unreal Player Collision view](https://dev.epicgames.com/documentation/unreal-engine/landscape-collision-guide?application_version=4.27) · [Existing desktop viewport tests](../../apps/editor-e2e/native-viewport.test.mjs)

## 266. Replace the bridge and ravine proxy floor in Castle Offense

**Files** · `D:/Projects/Castle Offense/assets/scenes/castle-offense.json` on a working copy,
`D:/Projects/Castle Offense/assets/terrain/`, and **new** `apps/editor-e2e/terrain-collision.test.mjs` using a small fixture.

1. Back up the castle scene. Bake grid-aligned chunks over the bridge rim, both rail landing zones, and the adjacent
   ravine. Replace or split only the overlapping terrain floor proxies, including slabs only where the bake replaces
   their support. Audit the effective union so no old low or floating box remains inside the replaced terrain area.
2. Keep the bridge deck, rails, court floors, doors, walls, and stairs. Compare results on both sides of the crop
   boundaries. Leave a reversible copy of the previous collision setup on D:.
3. Run Milestone 257 against the authored and exported pilot. Measure the feet against the highest valid triangle under
   the body footprint where terrain is the supporting collider. On a near-vertical face, check the descent path and
   landing on actual lower terrain. Compare the old and new bridge-center and gate routes.

~~~text
walkable rim: support matches the baked surface within 5 cm
ravine: no standing above visible ground on the old proxy shelf
bridge: deck and underside remain distinct, rails still block normal walking
~~~

**Done when** · Both rail jumps, the ordinary bridge and gate route, the real cliff fall, and the below-deck path pass.
Run the jump and fall checks in the packaged Editor and standalone Player. Compare Headless results at fixed ticks.

**Resources** · [Local Castle grounding and rail jump traces](<D:/Builds/qa/Castle Grounding>) · [Castle Offense source project](<D:/Projects/Castle Offense/project.json>)

## 267. Load adjacent collision tiles with world regions

**Files** · [Prepared region change](../../crates/engine-core/src/simulation_session/world_regions.rs),
[shared region runtime](../../crates/runtime/src/scene_editor/world_regions.rs),
[Player region loader](../../apps/game/src/world_regions.rs),
[Editor region loader](../../apps/editor-host/src-tauri/src/viewport/windows/world_regions.rs).

1. Bake adjoining tiles with shared edge samples and matching seam topology. Verify matching edges and explicit holes.
   Use the exact render geometry for the first full valley pass. Collect memory and tick data before considering a
   coarser collision variant.
2. Load and validate CPU collision before publishing a resident region. Acquire the complete region candidate once and
   swap its collision and region state at the existing fixed-step publication boundary. Apply the region-entry guard
   while required collision is missing. Keep old active terrain on cancellation, load error, or stale generation.
3. Release retired tiles once actors and active queries no longer need the previous snapshot. Prove repeated enter and
   exit cycles do not leak terrain memory. Keep visual LOD swaps independent of collision.

~~~text
prepare → validate edge samples and asset versions → publish region and collision → retire old snapshot
~~~

**Done when** · Cross a seam in both directions, including during a jump. A failed or stale load leaves the current region
walkable. Repeated crossings and residency cycles report bounded tile count, bytes, and per-tick visits.

**Resources** · [Unreal heightfield and level streaming](https://dev.epicgames.com/documentation/en-us/unreal-engine/landscape-overview#collision) · [World region tests](../../crates/engine-core/tests/world_regions_api.rs) · [World region precision tests](../../crates/engine-core/tests/world_region_precision_api.rs)

## 268. Qualify the valley build and record performance

**Files** · [Windows release script](../../apps/editor-host/build-windows-release.ps1),
[release qualification](../../scripts/qualify_release.py), and **new** `project-status/verification/terrain-collision.md`.

1. Export the full valley into a fresh D: folder after the pilot passes. Launch the copied game from outside the project
   tree. Run the same replay with recorded input and fixed intervals in Headless, Editor, and Player. Include rain on
   and off, region load failures, reopen/restart, and a no-terrain legacy project.
2. Record terrain bytes and tile counts, cold scene-load and region preparation time, collision candidate counts,
   p50/p95 fixed-step collision time, and peak process memory over 100 region entries/exits. Compare against the
   proxy-box baseline on the same Windows machine. Agree on numerical performance budgets before promoting the
   full-valley build, using the captured baseline and the game's frame budget.
3. Keep the fixture and replay gates in CI. Record Windows package paths, measurements, known limitations, and how to
   restore the previous Castle scene if the pilot needs another revision.

~~~text
evidence per run = project hash + bake hash + route + contact results + load and memory metrics
~~~

**Done when** · The full valley build meets the route and performance gates, the copied export runs independently, and
legacy box-only projects pass. The signed-off verification records exact commands and which tests ran on each host.

**Resources** · [Windows release rehearsal](../../scripts/rehearse_release.py) · [Existing release checks](../../tests/test_release_qualification.py) · [Rapier determinism guide](https://rapier.rs/docs/user_guides/rust/determinism/)
