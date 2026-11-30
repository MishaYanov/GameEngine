# Scene flow, world regions, and sequences

**Status** · Observed local work. Owner and acceptance criteria unconfirmed.

**Checkout** · Local `main` working tree at base `cc0e6b9`, inspected 2026-11-25.

The checkout contains `designs/scene-flow-and-streaming.md`, an editor scene-flow panel and contract, and related Rust
changes in `crates/engine-core/`, `crates/runtime/`, `apps/game/`, and the native editor host. Focused Rust tests and an
Angular scene-flow spec are also present. Their results were not checked for this handoff.

**Next step** · Locate the design draft and related changes in the checkout before running tests. If they are available,
inspect the diffs and confirm the intended first slice with the owner if needed. For the shared command contract, start
with
`cargo test --offline --locked -p engine-core --test scene_flow_api --test region_navigation_api --test sequence_api`,
then record the result here.

## Greatwood streamed forest verification

On 2026-11-29, the local main working tree at base `9126d81` was used to build and verify the
standalone `D:/Projects/Greatwood Streamed Forest` project. The test has 54,000 tree placements
in 36 separately editable 500 m cells across a continuous 3,000 × 3,000 m ground. The
persistent scene retains its ground, player, sunlight, and lightweight distant canopies.
Detailed regions preload within 110 m and retire beyond 185 m. The project stays outside
the engine repository and the bundled examples.

The original Editor's first Scene frame failed because its perspective far plane lost
precision after fitting the complete map. The local viewport camera change caps the
perspective depth ratio and keeps picking within the resulting draw distance. Two camera
regressions cover kilometre-scale framing and minimum zoom. Ten focused Windows Rust tests
passed in the D: camera harness. The rebuilt Windows package is in
`D:/Builds/editor/Greatwood Editor/Editor`.

Native acceptance opened the world and an editable cell, selected an individual tree,
and crossed from F03 to E03 in one Play session. The original cell retired as the player
continued north past the release threshold. Export included all 36 cells and its
standalone Player passed the native startup smoke. QA, the fixture manifest checks,
and the map overview are in `D:/Builds/qa/Greatwood Streamed Forest`.

## World authoring milestones

Planned November 30, 2026 on the local main checkout at 9126d81. The
[World authoring plan](../../history/roadmaps/world-authoring-289-304.md) defines milestones 289–304.
They cover map navigation, double-click framing, neighboring cell previews, Play From Here, streaming
diagnostics, grid creation, foliage and trails, cross-cell search and grouped edits, Agent proposals,
and Editor/Player replay. The implementation uses the same scene navigation, draft review, and history
as regular Editor authoring. See the verification notes below.

The previous portable Greatwood Editor directory and D: QA case are absent as of this check.
The fixed Windows executable and its adjacent release resources remain under
D:/Coding/Game Engine/target/windows-editor-cargo/x86_64-pc-windows-msvc/release.
The standalone Greatwood export remains under D:/Builds/games/Greatwood Streamed Forest.

## World authoring implementation

The **World** tab shows the cell layout. Select a cell to open its scene or start a temporary
Play session at the marked position. **Show Neighbors** draws saved edge-adjacent cells for
context in the Scene view. **Find Object in Project** searches scene drafts and saved cells
by key or name. **Create Grid** previews scene IDs, paths, bounds, and the residency budget
before registering the grid.

Foliage painting uses a bounded, seeded brush and a weighted model palette. Use **Preview Stroke**
to review placements or removals. Brushes own the plants they create. Imported trees and hand-placed
props retain their existing authored identity. The trail tool writes a generated GLB with the authored
points embedded in it. Open the persistent world to create or edit a trail, then review plant removals
by cell before applying clearance. One Undo restores the clearance across all affected scenes.
The Agent takes an exact trail, cell list, and keep-asset IDs through the same grouped editor operation.

The first-time trail-save check revealed a missing destination directory on new projects. The asset
transaction now verifies the new directory before the host compares the generated path to registered
scene destinations. Generated revisions are content addressed so Undo can refer to previous assets.

Verification uses the retained standalone export at
`D:/Builds/games/Greatwood Streamed Forest/project.json`. Every test copies assets to a scratch
project on D:. The former Editor reproduced `Degenerate frustum plane` on the first view.
The fixed Editor presented both Scene and Game after a resize. The scoped Play From Here
test confirmed that Stop returns to the source scene and ordinary Play uses the authored spawn.
The grouped edit integration also verified one Undo/Redo, an interrupted Save All after its first
cell, and recovery of the remaining cell.

### Load measurements

Three independent Editor processes per build opened the same 54,000-tree fixture at a
1,440 × 900 WebView size and a 1,095 × 598 native viewport. The Windows file cache was
uncontrolled. The figures describe these trials and the 95th percentiles are descriptive.

| Measurement                                 | Prior median | Updated median |
|---------------------------------------------|-------------:|---------------:|
| Open the project to its first native frame  |     3,357 ms |       2,902 ms |
| Open F03 for the first time                 |       372 ms |         325 ms |
| Reopen F03 in the same session              |       386 ms |         309 ms |
| Select to Hierarchy highlight, first visit  |        34 ms |          33 ms |
| Select to Hierarchy highlight, repeat visit |        14 ms |          15 ms |

The median native GPU preparation phase used 1,942 ms of the final package's first
frame. The median Editor working set was 311 MiB at startup, 264 MiB on the first F03
visit, and 278 MiB on return. The full reports and package hashes are under
`D:/Builds/qa/Greatwood World Authoring/qualification-baseline` and
`D:/Builds/qa/Greatwood World Authoring/qualification-windows-loads`.

### Portable Editor acceptance

`D:/Builds/editor/Greatwood World Workspace/Editor` passed startup, resize, and Game
presentation on Greatwood. The F03 World Map test took 395 ms from click to native
presentation. A native double-click brought the camera from 838.8 m to 19.3 m from the
tree, with the camera update observed after 124 ms. Show Neighbors loaded E03, F02,
and F04. Play From Here kept the authoring session on F03 and preserved the saved cell bytes
after Stop. The native reports are under
`D:/Builds/qa/Greatwood World Authoring/workspace-release`.

Distant canopies use baked models from brush-authored placements. Changes to placements,
their model revisions, or the generator version make the cell proxy stale. The old proxy
remains available until the Editor accepts the replacement. The runtime uses cell residency
to choose between that proxy and the full meshes. Legacy authored LOD pairs remain readable.

### Fresh project qualification

The packaged Editor passed the full authoring workflow with a fresh First Playable
project. It created a two-cell grid, applied one Agent-reviewed foliage stroke and one
manual stroke, saved a terrain-following trail, and found a planted object in its cell.
One Undo restored the plants after a reviewed two-cell clearance. Save All and reopening
kept the scene and trail editable. The canopy build produced a native asset. A keyboard
route crossed the boundary in 96 ticks, and the replay crossed in the same number of
ticks. The exported game included both cells, the trail and canopy meshes, and passed
standalone startup. Details are in
`D:/Builds/qa/Greatwood World Authoring/creation-export`.

The final Editor suite passed 922 Angular tests. Native checks covered precise spawn
validation, stable foliage and canopy generation, active and inactive scene search,
one-Undo clearance and recovery, and review token validation. In the packaged missing-cell
case, the World tab named E03 and the Retry action loaded it in the original Play run.

Export now compares the saved SHA-256 fingerprints against the source documents that the
compiler captured. This prevents a false disk conflict when a freshly written scene is
parsed again while preserving rejection of actual changes.

### Greatwood route evidence

The standalone Player crossed F03 into E03 and retired F03 below Z=815 m in one
run. The route trace recorded 90 grounded samples and ended near Z=806 m.
The Greatwood paired replay is still unqualified: Windows denied foreground focus
during the Player-to-Editor handoff and again during a single-window replay.
The fresh two-cell project separately passed record/replay in Editor Play.
The three-run load comparison remains available, while a repeatable Greatwood
Play seam timing and memory series still requires reliable native focus.

The final portable package is at `D:/Builds/editor/Greatwood Windows Editor/Editor`.
Its fresh-project pass through save, reopen, canopy, export, and standalone startup is in
`D:/Builds/qa/Greatwood World Authoring/creation-verified`. The compiler also passed
Windows path capitalization and external file change tests.
