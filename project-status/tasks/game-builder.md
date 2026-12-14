# Game Builder

Implemented alongside [World Builder](world-builder.md) on local `main`, based on `0d3ffc1`, 2026-12-14.
The goal is to make a blank project playable in less than a minute and reuse the setup in an existing scene.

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
