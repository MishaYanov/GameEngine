# Greatwood world authoring · Milestones 289–304

**Status** · Proposed November 30, 2026. Continues the [Agent-first Editor roadmap](editor-agent-first-269-288.md).

**Goal** · Build a partitioned forest through the Editor. Lay out cells, paint foliage, draw trails, find objects, test
a boundary crossing, and export the world. Use Greatwood as an external fixture on D: and make a QA copy before edits.

Greatwood covers 3,000 × 3,000 m, with 54,000 trees in 36 cells. Scene Flow already shows region bounds, settings,
and resident cells. Runtime streaming loads and unloads regions around the player. Greatwood's content was generated
by a script. One verified Editor run reached its first frame in 3.087 s, with 1.938 s in GPU preparation. Opening F03
took 243 ms. Selecting a tree through search and the Inspector took 321 ms. These are individual measurements.
[Greatwood handoff](../../project-status/tasks/scene-flow-and-streaming.md)

Build 289–294 for navigation and Play. Build 295–301 for world creation. Build 302–304 for Agent edits, replay,
and performance. Snippets show proposed contracts. **New** marks a proposed file. Link each Windows test report
from the implementation handoff.

## 289. Make the large-map camera test repeatable

**Files
** · [Desktop harness](../../apps/editor-e2e/desktop.mjs), [camera tests](../../apps/editor-host/src-tauri/tests/unit/viewport_tools/camera.rs),
**new** apps/editor-e2e/world-authoring.test.mjs.

Accept the external Greatwood manifest and record the Editor executable hash with each test. Check the default
Perspective frame and object picking at close zoom. Capture Editor Scene and Game views separately to distinguish
a camera or viewport crop from an issue visible in the Player. Include fixed window sizes and a resize.

~~~js
assert.equal(initialCamera.settings.projection, 'perspective');
assert.equal(firstFrame.scene_load.stage, 'presented');
assert.equal(firstFrame.error, null);
~~~

**Pass when** · The known older build reproduces the degenerate frustum error. The fixed build opens the complete
map in Perspective and still frames a small selected object. A future failure includes the build path, camera,
view, and image.

**Resources** · [Editor camera depth range](../../apps/editor-host/src-tauri/src/viewport_tools/camera.rs) ·
[Native viewport test patterns](../../apps/editor-e2e/native-viewport.test.mjs)

## 290. Add a World Map workspace

**Files** · [Workspace tabs](../../apps/editor/src/app/modules/editor/workspace/workspace-tabs/workspace-tabs.ts),
[Scene Flow map](../../apps/editor/src/app/modules/editor/workspace/scene-flow/scene-flow.html),
**new** apps/editor/src/app/modules/editor/workspace/world-map/world-map.ts.

Reuse Scene Flow's bounds data. Add pan, zoom-to-cursor, Fit World, and a scale bar. Mark the active cell and,
during Play, the player location. Provide a keyboard-accessible cell list with the same selection and named states.

~~~ts
interface MapCell {
    sceneId: string;
    title: string;
    bounds: RegionBounds;
}
~~~

**Pass when** · All 36 cells appear in the correct order. The World Map stays usable at 760 CSS pixels, and mouse
and keyboard can both select F03 and identify its current state.

**Resources
** · [Scene Flow draft data](../../apps/editor/src/app/modules/editor/workspace/scene-flow/scene-flow-draft.ts) ·
[Unreal World Partition window](https://dev.epicgames.com/documentation/en-us/unreal-engine/world-partition-in-unreal-engine#loading-and-unloading-regions-in-the-editor)

## 291. Double-click a cell or object to frame it

**Files** · [Workspace coordination](../../apps/editor/src/app/modules/editor/workspace/editor-workspace.ts),
[Hierarchy rows](../../apps/editor/src/app/modules/editor/workspace/scene-entities-panel/scene-entities-panel.html),
[scene switching](../../apps/editor/src/app/core/editor/editor.service.ts),
[native framing](../../apps/editor-host/src-tauri/src/viewport_interaction/navigation.rs), and World Map from 290.

Single-click selects. Double-click a World Map cell to open and frame it. Double-click a Hierarchy object to
fit it in the Scene camera. Use the same Frame Selection action as F. Wait for the scene and selection acknowledgement.
Cancel an older frame request when the user picks something else. Preserve drag and folder disclosure behavior.

~~~ts
await switchSceneRespectingDrafts(hit.sceneId);
await selectThroughEditorCommand(hit.objectKey);
await viewport.action({type: 'frame_selection'});
~~~

**Pass when** · Double-click F03, then double-click Woodland Oak F03-0001. The camera fits the tree. F produces the
same result. Canceling an unsaved changes prompt keeps the original scene and camera.

**Resources** · [Frame Selection action](../../apps/editor/src/app/core/editor/editor-actions.ts) ·
[Scene toolbar](../../apps/editor/src/app/modules/editor/workspace/viewport-toolbar/viewport-toolbar.html)

## 292. Preview neighboring cells in Edit

**Files** · [Host scene documents](../../apps/editor-host/src-tauri/src/editor/documents.rs),
[viewport draw](../../apps/editor-host/src-tauri/src/viewport/windows/draw.rs),
**new** apps/editor-host/src-tauri/src/viewport/windows/edit_region_preview.rs.

Add Show Neighbors for edge-adjacent cells. Load their geometry in a bounded read-only layer with boundary outlines.
Keep one active editable document. Exclude previews from picking, selection, save, and undo. Reject load results from a
previous cell or workspace generation.

~~~rust
struct NeighborPreview {
    active_scene: SceneId,
    visible_neighbors: Vec<SceneId>,
    workspace_generation: u64,
}
~~~

**Pass when** · F03 can be edited with E03 visible. Changing scenes or disabling previews releases the old layer.
Saving F03 preserves the E03 document.

**Resources** · [Runtime region geometry loading](../../crates/runtime/src/scene_editor/world_regions.rs) ·
[Editor mesh selection targets](../../apps/editor-host/src-tauri/src/viewport_interaction.rs)

## 293. Start Play at the clicked spot

**Files** · [Viewport context menu](../../apps/editor-host/src-tauri/src/commands/editor/viewport_menu.rs),
[Editor Play](../../crates/engine-core/src/editor/play.rs),
[region navigation](../../crates/engine-core/src/project/region_navigation.rs), and World Map from 290.

Add Play From Here to the Scene and World context menus. Resolve an actual ground position and check clearance for
the authored player collider. Preview the start marker and prepare the destination cell. Start a temporary Play
session there, then restore the Edit camera on Stop. Show an explicit reason for unavailable start points.

~~~ts
interface PlayFromHere {
    worldId: string;
    position: readonly [number, number, number];
    headingRadians: number;
}
~~~

**Pass when** · Starting near F03/E03 puts the player on the ground. Canceling a pending load or stopping Play preserves
the authored spawn. The ordinary Play action still uses that spawn.

**Resources** · [Streaming scheduler](../../crates/runtime/src/world_streaming.rs) ·
[Unreal Play-in-Editor map shortcuts](https://dev.epicgames.com/documentation/en-us/unreal-engine/world-partition-in-unreal-engine#useful-shortcuts-and-options-in-the-world-partition-window)

## 294. Explain what streaming is doing

**Files** · [Editor region adoption](../../apps/editor-host/src-tauri/src/viewport/windows/world_regions.rs),
[frontend viewport status](../../apps/editor/src/app/core/editor/viewport-editor.models.ts),
[standalone region handling](../../apps/game/src/world_regions.rs).

Expose a bounded history of region events keyed by Play session and cell. Show queued, loading, loaded, unloaded,
or failed. Show when a cell holds the player at a boundary. Provide a cell-specific error and Retry action.
Report load timing, frame time, and retained asset bytes as separate measurements.

~~~ts
type RegionPhase = 'queued' | 'loading' | 'loaded' | 'unloaded' | 'failed';
interface RegionEvent { runId: string; cellId: string; phase: RegionPhase; elapsedMs?: number; }
~~~

**Pass when** · A crossing shows E03 loading and F03 unloading. A missing asset in a scratch copy identifies the cell
and cause. Restoring the asset and using Retry loads the cell within that Play session.

**Resources
** · [Scene Flow region status](../../apps/editor/src/app/modules/editor/workspace/scene-flow/scene-flow.html) ·
[Native load timing](../../crates/runtime/src/scene_load_timing.rs)

## 295. Draw and create a grid

**Files** · World Map from 290, [scene catalog](../../crates/engine-core/src/scene_catalog.rs),
[region validation](../../crates/engine-core/src/project/world_regions.rs),
**new** apps/editor-host/src-tauri/src/commands/editor/world_grid.rs.

Drag out a rectangle and enter a cell size. Preview scene names, world bounds, gaps, overlaps, and capacity.
Use existing limits, including the 64-scene project cap and eight resident cells. Publish the manifest and new
cell files as one recoverable operation. Use a conflict check before undoing cells subsequently edited by the creator.

~~~rust
struct GridDraft {
    world: SceneId,
    origin_xz: [f32; 2],
    cell_size_metres: f32,
    columns: u16,
    rows: u16,
}
~~~

**Pass when** · Create a 6 × 6 grid, save, and reopen. A forced write failure preserves the old manifest and leaves
no partial grid.

**Resources
** · [Project manifest](../../crates/engine-core/src/project.rs) · [Compiler preflight](../../compiler/src/preflight.rs)

## 296. Find objects across all cells

**Files** · [Command palette](../../apps/editor/src/app/modules/editor/workspace/command-palette/command-palette.ts),
[host documents](../../apps/editor-host/src-tauri/src/editor/documents.rs),
**new** apps/editor-host/src-tauri/src/editor/project_object_index.rs.

Index stable key, name, scene, and hierarchy path in the background. Read current drafts where available. Put
exact matches first, limit result counts, and refresh changed scenes. Reveal through the safe open-and-frame path
from 291. Offer Ask Agent About This with the exact reference.

~~~ts
interface ProjectObjectHit {
    sceneId: string;
    objectKey: string;
    displayName: string;
    hierarchyPath: string;
}
~~~

**Pass when** · Two objects with the same name in A01 and F03 have distinct results. A draft rename updates search.
A stale result clearly reports why the object cannot be opened.

**Resources** · [Agent target resolution](../../apps/editor-host/src-tauri/src/editor/agent_proposals.rs) ·
[Hierarchy viewport](../../apps/editor/src/app/modules/editor/workspace/scene-entities-panel/hierarchy-viewport.ts)

## 297. Preview a foliage brush

**Files** · [Viewport authoring gestures](../../apps/editor-host/src-tauri/src/viewport_interaction/authoring.rs),
**new** crates/engine-core/src/editor/foliage.rs,
**new** apps/editor/src/app/modules/editor/workspace/foliage/foliage.ts.

Add an asset palette, weights, brush radius, minimum spacing, and scale and yaw ranges. Sample native scene surfaces.
Use a stored seed and stable ordering so preview and apply give the same result. Show accepted and rejected
placements. Begin with one active cell and a bounded preview.

~~~rust
struct ScatterStroke {
    seed: u64,
    minimum_spacing_m: f32,
    radius_m: f32,
    palette: Vec<WeightedFoliageAsset>,
}
~~~

**Pass when** · An identical stroke previews identical positions and models. The brush respects spacing and cell edges.
Esc clears the preview and preserves the authored scene.

**Resources** · [Scene editing lifecycle](../../apps/editor/src/app/modules/editor/workspace/scene-editing.service.ts) ·
[Unreal Foliage Mode](https://dev.epicgames.com/documentation/en-us/unreal-engine/foliage-mode-in-unreal-engine)

## 298. Paint and erase with one Undo

**Files** · Foliage planner from 297, [scene transactions](../../crates/engine-core/src/editor/transaction.rs),
[Editor command contracts](../../apps/editor/src/app/core/editor/editor.models.ts).

Commit a brush stroke as one scene transaction. Store stable IDs and a typed foliage marker. Limit erasing and replacing
to reviewed instances with that marker. Add a trunk collider preset and show how many objects the stroke would add.
Reject a changed revision or invalid asset before editing any tree.

~~~rust
enum FoliageEdit {
    Place { instances: Vec<PlannedTree> },
    Erase { instance_keys: Vec<EntityKey> },
}
~~~

**Pass when** · Paint 500 trees, erase a subset, Undo and Redo, then save and reopen. IDs, transforms, and collider
settings survive. An invalid model leaves the entire stroke unapplied.

**Resources** · [Atomic native Agent proposals](../../apps/editor-host/src-tauri/src/editor/agent_proposals.rs) ·
[Scene object limits](../../crates/engine-core/src/scene_data.rs)

## 299. Draw trails with a foliage clearance strip

**Files** · [Native placement](../../apps/editor-host/src-tauri/src/viewport_interaction/authoring.rs),
[asset authoring](../../apps/editor-host/src-tauri/src/commands/editor/asset_authoring.rs),
**new** crates/engine-core/src/editor/trail.rs.

Start with editable points, path width, and a clearance distance. Preview a ground-following ribbon with repeatable
texture scale in metres. Save the points and derive the mesh through one deterministic builder. Keep the derived meshes
in standard export dependencies. Show trees inside the clearance strip for separate review.

~~~rust
struct TrailDraft {
    points: Vec<[f32; 3]>,
    width_metres: f32,
    foliage_clearance_metres: f32,
}
~~~

**Pass when** · Draw a trail across F03 and E03, reopen it, change its width, and export. New brush strokes leave the
trail and its clearance strip open.

**Resources** · [Native picking](../../apps/editor-host/src-tauri/src/viewport_tools/picking.rs) ·
[Compiler asset dependencies](../../compiler/src/dependencies.rs)

## 300. Apply one edit across multiple cells

**Files** · [Core scene documents](../../crates/engine-core/src/editor/scene_documents.rs),
[host document saving](../../apps/editor-host/src-tauri/src/editor/documents.rs),
**new** apps/editor-host/src-tauri/src/editor/world_edit.rs.

Split foliage strokes and trail clearing by the owning cell. Validate all document revisions, IDs, and capacities
before changing any cell. Group the result into one Undo command. Extend crash recovery to a grouped save and test
an interrupted write between cells. Keep unsaved work available when a conflict is found.

~~~rust
struct WorldEditPlan {
    expected_revisions: Vec<(SceneId, u64)>,
    changes_by_scene: Vec<SceneFoliageEdit>,
}
~~~

**Pass when** · Clear a 10 m strip across F03 and E03 and restore it with one Undo. A stale E03 revision or
interrupted save leaves no half-cleared trail after recovery.

**Resources
** · [Document recovery commands](../../apps/editor-host/src-tauri/src/commands/editor/document_recovery.rs) ·
[Core transaction behavior](../../crates/engine-core/src/editor/transaction.rs)

## 301. Rebuild distant canopies after edits

**Files** · [World detail records](../../crates/engine-core/src/project/world_regions.rs),
[detail selection](../../crates/runtime/src/scene/render.rs),
**new** compiler/src/world_canopy.rs.

Add Rebuild Distant Canopy for changed cells. Hash source placements and model revisions, mark stale proxies in World,
and build replacements in the background. Use a stable region availability signal instead of depending on a particular
tree remaining in the cell. Keep the previous valid proxy during rebuild or cancellation.

~~~rust
struct CanopyBuildKey {
    scene: SceneId,
    placement_sha256: [u8; 32],
    generator_version: u32,
}
~~~

**Pass when** · Clearing two cells marks only those proxies stale. The rebuilt distant view shows the cleared strip.
An unloaded neighbor remains visible through its proxy.

**Resources** · [Compiler proxy checks](../../compiler/src/preflight.rs) ·
[Unreal cell proxy meshes](https://dev.epicgames.com/documentation/en-us/unreal-engine/world-partition-hierarchical-level-of-detail-in-unreal-engine)

## 302. Let the Agent propose the same edits

**Files** · [Agent review UI](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-change-review.ts),
[native Agent proposals](../../apps/editor-host/src-tauri/src/editor/agent_proposals.rs), and world edits from 300.

Give the Agent the selected cells, exact trail, and foliage palette. Start with placing from approved assets and
thinning
around a path. Validate the requested scope and revisions. Highlight affected trees, show per-cell counts, and apply
using the same command as the manual tool. Offer a new preview if a relevant scene changes.

~~~ts
interface ThinFoliageProposal {
    cellIds: readonly string[];
    trailKey: string;
    withinMetres: number;
    keepAssetIds: readonly string[];
}
~~~

**Pass when** · “Thin the trees within 10 metres of this trail. Keep the oaks.” affects only the approved trees in
the selected cells. Ambiguous targets prompt a choice. One Undo restores the edit.

**Resources** · [Previous Agent proposal milestones](editor-agent-first-269-288.md) ·
[Agent task context](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-task.models.ts)

## 303. Record and replay a boundary crossing

**Files** · [Editor Play loop](../../apps/editor-host/src-tauri/src/viewport/windows/play.rs),
[standalone Play loop](../../apps/game/src/play.rs),
**new** crates/engine-core/src/play_route_replay.rs,
**new** apps/editor-e2e/world-route.test.mjs.

Record tick-stamped player input, start pose, fixture revision, and expected outcomes. Replay through the same input
pathway in the Editor and exported Player. Check asynchronous region readiness by distance and time windows.
Show cell load failure, blocked movement, ground support loss, or unexpected restart.

~~~ts
const crossing = {
    from: 'cell-f03', into: 'cell-e03', boundaryZ: 1000,
    releaseAfterZ: 815, preserveRun: true, remainGrounded: true,
};
~~~

**Pass when** · Both hosts replay the route into E03, retire F03, and keep the player grounded in the same run.
An intentional data error points to the affected cell and boundary.

**Resources** · [Camera replay format precedent](../../crates/engine-core/src/camera_replay.rs) ·
[Native Desktop tests](../../apps/editor-e2e/native-viewport.test.mjs)

## 304. Measure responsiveness and qualify the whole workflow

**Files** · Benchmark from 289, [load timing](../../crates/runtime/src/scene_load_timing.rs),
[GPU asset manager](../../crates/runtime/src/assets/asset_manager.rs),
[Editor export panel](../../apps/editor/src/app/modules/editor/workspace/project-build/project-build.ts),
[soak tests](../../apps/editor-e2e/authoring-soak.test.mjs).

Measure cold and warm open, selection-to-highlight, boundary frame spikes, and memory after repeated crossings.
Record the build, machine, display scale, and viewport size. Use the trace to select the largest repeatable delay.
Then run the complete workflow on a new project. Create a grid, paint, draw a trail, search, preview an Agent
edit, Undo, replay, save, reopen, and export. Run ordinary small-scene authoring checks as well.

~~~js
const metrics = ['openToPresentMs', 'selectionToHighlightMs', 'seamFrameMs'];
const summary = summarizeByBuildAndCacheState(runs, metrics, ['p50', 'p95']);
~~~

**Pass when** · The comparison uses the same fixture and measures variability. The packaged Editor completes the
whole workflow, stays responsive during loading, and exports every authored cell.

**Resources** · [Editor delta updates](../../apps/editor/src/app/core/editor/editor.service.ts) ·
[Greatwood acceptance history](../../project-status/tasks/scene-flow-and-streaming.md) ·
[Windows release script](../../apps/editor-host/build-windows-release.ps1)

## Implementation verification

The Windows package and measured evidence are listed in the
[scene-flow and streaming handoff](../../project-status/tasks/scene-flow-and-streaming.md).
That handoff includes the before/after camera case, the verified World Map workflow,
the fresh-project export, and the Greatwood route and load results. The Greatwood
paired replay and repeated Play seam measurements remain qualification items because
Windows denied foreground focus to the isolated test windows.
