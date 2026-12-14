# World Builder

Local implementation on `main` based on `0d3ffc1`, 2026-12-14. All ten
[roadmap milestones](../roadmaps/world-builder-buckets.md) ship alongside [Game Builder](game-builder.md).

## Acceptance workflow

Open **World → World Builder → Forest Clearing** in a blank project. Set a drawing or segment override,
then use **Generate World → 3D Preview → Close 3D → Apply Changes**. Reroll Wildflowers, check that the
gate stays pinned and undo the scene edit. Save a blueprint in Library. Use **World → Set up player in
Game Builder**, review the player setup, save, reopen and play. The exported game runs from baked assets.

- The Angular panel lives under `apps/editor/src/app/modules/editor/workspace/world-builder`.
  Points, lines, areas, holes and brush masks support snapping, weighted selection, overrides and draft history.
  Save a blueprint to retain unapplied edits. Portable files reference custom models, textures and static layouts.
  Import those dependencies separately and reconnect missing sources in Buckets.
- `crates/engine-core/src/editor/world_builder` generates a shared height field, erosion, drainage, surfaces,
  trails, modular walls and vegetation. Seeds, stable slot IDs and local rerolls reproduce placement choices.
  Changes to blockers and clearance can affect neighbouring placements.
- `apps/editor-host/src-tauri/src/editor/world_builder` checks scene ownership, terrain collision and navigation
  across streaming cells. The runtime stages assets in `crates/runtime/src/assets/project_assets/world_builder.rs`.
  Each accepted batch is one undoable edit. Retain `authoring/world-revisions` with the project for regeneration.
  Undo restores the previous revision and keeps reusable catalog assets.
- Shared buckets and portable worlds live in `authoring/buckets` and `authoring/worlds`. Design and story
  documents can refer to layers, drawings and buckets. The eight MCP tools cover inspection, lists, reads,
  preview, polling and proposal submission. The desktop reviews and applies changes under the existing grant.

## Verification on Windows

- On 2026-12-14 the standard x64 installer `Game Engine_0.1.0_x64-setup.exe` was built locally
  with NSIS 3.13 and the optional Dashboard. The unsigned file is in
  `D:\Builds\Game Engine\20261214-builders` outside Git. Its SHA-256 is
  `3163e126d8f27516cd618054677578984b4961ae88bdab01f54dd2899a614af3`.
  The archive passed integrity checks. Four tests passed against the extracted installer files
  using the release profile, Game Builder and World Builder desktop suites. Setup and uninstall
  were not run on the existing installation.
- `npm --prefix apps/editor test -- --watch=false` passed 1,173 tests across 142 files, including the
  accessibility checks. The offline portable release built successfully.
- Offline Cargo tests passed 884 checks across the editor host (245), engine core and affected integration
  suites (293), bridge, compiler and runtime (318), and agent and worker (28). This includes four opt-in
  engine checks rerun in release mode. Eight other opt-in tests were skipped for device, timing, junction
  or separate launch requirements.
- All three packaged Game Builder and World Builder tests passed. The forest test passed twice on the
  final package, including a drawn crate, an extra fence segment, the pinned gate, a selective reroll,
  grouped undo, the player spawn at X = −8 m, play after reopen and standalone launch with the source moved.
- On this machine the edited forest took 269–281 ms from Generate to review and 296–310 ms from Apply
  to a new scene revision. The native preview reported 578 instances, 23,550 triangles and 29 draw calls.
  Editor working set rose from about 152 MiB to 171–172 MiB in Play. WebView frame intervals during
  review and apply reached 18.1 ms at p95. Repeated GPU status values cannot establish frame throughput.
  Isolated release generation over 20 samples had a median of 0.49 ms for 243 placements and 6.74 ms
  for 5,545. Those timings exclude navigation, file access and the UI.

## Limits and follow-up

- Each bucket accepts eight entries. A terrain tile supports four materials. Review another batch after
  16 cells, 500 placements in one cell or 2,000 changed objects. Reduce the area above 32,768 candidates.
- Sculpt deltas require matching terrain bounds and topology. Regeneration stops on conflicting manual
  paint, tile settings or navigation. Review the conflict before restoring or clearing any authored work.
  The detached 3D preview limits dependencies to 256 MiB and warns about uncatalogued models.
- For a repeat check, point `GAME_ENGINE_EDITOR_E2E_PACKAGE` at a fresh engine-only portable Editor,
  set a temporary `GAME_ENGINE_EDITOR_E2E_ROOT` and run
  `node --test --test-concurrency=1 apps/editor-e2e/world-builder.test.mjs apps/editor-e2e/game-builder.test.mjs`.
