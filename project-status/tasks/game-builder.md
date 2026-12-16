# Game Builder

Implemented alongside [World Builder](world-builder.md) on local `main`, based on `0d3ffc1`, 2026-12-14.
The goal is to make a blank project playable in less than a minute and reuse the setup in an existing scene.

## Authoring integration · 2026-12-17

Local `main` based on `2bcb1693`. The bug fixes in `d348b28b` and the editor features in
`ca8ff965` integrate the December 16 changes described below. The installed Editor and Player
and the published Alpha remain unchanged.

- In `crates/engine-core/src/editor/game_builder/objective.rs`, reapplying a renamed Key & Door
  rule preserves its ID when the player, pickup and gate match. The regression reopens a saved
  scene and applies twice. Conflicting rules on the pickup fail preview and apply without changing
  the scene or its revision. Review them in the Inspector before retrying.
- In `apps/editor/src/app/modules/editor/workspace/components/machine-action-editor.ts`, each
  material parameter owns its draft. Switching directly from emission intensity to dissolve
  displays the neutral value even before blur. A separate edit verifies the displayed and
  committed values agree after rounding.
- The isolated bug-fix commit passed strict Angular compilation and 194 focused tests.
  The combined editor passed strict compilation, all 1,300 tests and the production bundle
  check. A graph test timed out during parallel compilation, then passed in isolation and on
  the full four-worker rerun.
- All 844 regular Engine Core tests and the seven optional release measurements passed,
  along with 53 focused Runtime tests. The nine Rust files passed rustfmt. Engine Core Clippy
  reported warnings only in unchanged files.
- The portable Windows build passed nine desktop tests covering Hierarchy and Inspector edits,
  Particle Designer reopen, Input Maps save and reopen, the painted NPC and objective, Game
  Builder and controller exports, terrain seams and World Builder player setup and export.
  The local site build checked 30 pages and passed eight tests. The help corpus and search
  suites passed all eight checks.

The integration checks are complete. For a release, build a new package from the committed
sources and verify the installer separately. The [December 16 installation](windows-editor-release.md)
predates these commits.

## Alpha authoring fixes · 2026-12-16

Local work on `main` started at `7cf6bd5`. Concurrent materials development advanced HEAD to
`b3c0b9d` during verification. Supply pickup recovery landed in `94978861`. See the
[Windows release handoff](windows-editor-release.md) for the later local Alpha refresh.

- Project and workspace command errors use a dismissible message outside the layout. The native
  viewport clips the message bounds using its existing tool mechanism. Creation feedback and
  selection details share a fixed space in the hierarchy. A failed edit rollback retains the original
  error and retry action even when another field was already queued.
- Ordinary decimal inputs display hundredths and round edited values. Untouched fields keep their
  precision. Integers, small nonzero values, fine adjustments and rotations that require unit
  quaternions retain their specific handling.
- Input Maps opens the draft's project bindings or selected asset for **Add New Action**. Project
  edits use Apply Bindings and Save All. Asset edits use the existing asset save operation.
  Conditional overrides survive addition and reopen.
- Spawning includes missing player and map prerequisites. Terrain and World Builder have a return
  action. Returning with generated ground keeps the draft and avoids adding a second room.
- The Engine Core Delete Selection command removes incident navigation and pickup references in
  the same history entry. Optional pickup visuals can be removed independently. Explicitly
  applying a Builder step again can restore missing Guide or objective objects and interactions.
  Custom state machine, prefab and project references still undergo normal validation.

The initial regression reproduced ten rejected deletions, including the Guide, its destination,
the key visual, the gate and several players. The corrected test deletes and undoes every generated
object in all five profiles. Companion tests cover transaction commit, Undo, Redo, scene JSON
round trip, Play, Stop and rebuilding. The focused Engine Core suite passed 332 checks with three
benchmark-only skips. The Runtime input asset persistence test also passed. Scoped Clippy reported
one enum-size warning in `linked_prefab.rs`. Formatting and whitespace checks passed on the fixes.

All 1,271 Angular tests and the production bundle and entry-point checks passed. The suite used four Vitest
workers to avoid timeouts under concurrent builds. Native visual interaction, installer and E2E
checks were excluded from this task. Verify the visual placement of command errors in a subsequent
desktop build when interactive testing resumes.

## Authoring

Open **Game → Game Builder** or the Builder drawer in an open project. Select the FPS profile and use
**Build Essentials → Apply Changes → Play Test**, or review individual steps. Save All persists the
scene and project. Reapplying a matching layout keeps it. Replacing generated parts requires an explicit
choice and can remove manual edits to those parts. Capture a selection or save a blueprint first.

The core planner lives in `crates/engine-core/src/editor/game_builder`. It validates detached documents,
places the player on supported ground and commits one undoable history change. The host stages the built-in
cube through the existing asset catalog. Undo leaves reusable catalog assets available.
The Angular panel is in `apps/editor/src/app/modules/editor/workspace/game-builder`.

- Six essential steps cover player, camera, input, start position, map and lighting. Optional steps add
  a destination follower and a Key & Door objective. The follower needs existing navigation or suitable
  axis-aligned generated floors. Additional actions open the native editor's existing specialist tools.
- Save a blueprint to preserve the sketch and chosen steps. The editor does not reconstruct a prior sketch
  from edited geometry. Selection capture preserves static layout hierarchies, transforms, appearance and
  colliders. Gameplay, linked prefab and specialized world objects use their own authoring paths.
- Blueprint files in `authoring/blueprints` use schema 1 and the suffix `.gameblueprint.json`.
  Export carries built-in geometry and references to custom assets. Missing assets need reconnecting.
  Blueprint and Markdown transfers use the trusted desktop file chooser and a new destination filename.
- Guided game, story, level, character and technical documents are Markdown under `authoring/design`.
  Use a checklist and project links for verifiable requirements. Suggestions derived from prose need review.
  The local checks cover structure, dependencies and live references. Narrative quality remains a human
  or AI review. Neither library ships with the standalone game.

## Agent access

Use the existing expiring desktop MCP grant. Game Builder adds 14 read tools and two proposal tools
in the host's `mcp_access/game_builder.rs`. Use `setup.profiles`, `setup.inspect`, `setup.preview`
and then `setup.propose` with the same recipe and preview hash. Enable **Allow proposals** separately
in Game Builder. Refresh there to review, decline or apply a pending request. Clients cannot apply directly.

Share a saved document revision explicitly before using it with Agent or MCP. Saving again ends sharing.
Project Markdown is indexed only for the approved hash. `design.search`, `design.validate`,
`tasks.list` and `tasks.verify` expose evidence. `design.propose` requests an editor-reviewed change.
The external tool argument limit is 4 KiB. Use a saved blueprint ID for a large layout.

## Verification

On 2026-12-14 the tested suites passed 1,676 tests with 3 ignored. The totals include 1,162 Angular
tests, 253 engine tests, 231 desktop host tests, 28 Agent tests and 2 packaged Windows workflows.
The Angular production build and offline portable Editor build passed. The latter used release
optimization level 1 for functional testing. Release performance remains unmeasured.

Both packaged workflows passed twice in succession. One drew a 100-cell floor, undid and redid it,
applied all eight steps in one revision and entered Play. The other started with a blank project,
entered Play in under a minute, saved a blueprint and private document, then exported a standalone
game. Its startup smoke test passed with the source project moved out of reach.

See the [World Builder handoff](world-builder.md) for the combined installer and verification results.
