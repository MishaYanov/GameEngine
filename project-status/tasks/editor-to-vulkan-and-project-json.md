# Editor actions, Vulkan and project files

**2026-12-16 · Seven fixes verified. Hold the Windows Editor release.** Codex coordinated the fixes on local `main`
at `e24ab8454120b690ba76e3263b92023c9e258c59`. The index and worktree were clean before the initial audit.
Changes are in this checkout only. Include the new `editor/documents/dependent.rs` module when committing.
No installer, installed application, update feed or live project was changed.

## Five desktop regressions

1. **Dependent saves.** Build Essentials → Apply → Scene → Save Scene used to write a local player without
   its jump binding. Save Scene and Save Project now validate against the persisted counterpart using
   [ProjectData](../../crates/engine-core/src/project/behavior.rs). The [host](../../apps/editor-host/src-tauri/src/editor/documents.rs)
   publishes independent changes first. For incompatible edits a [locked recovery file](../../apps/editor-host/src-tauri/src/editor/documents/dependent.rs)
   holds the original scene bytes until the checked manifest rename. A failure restores the original bytes.
   Open and reload handle interrupted writes before validating scenes. External changes stop recovery.
   [Regression coverage](../../apps/editor-host/src-tauri/tests/editor_workspace/documents.rs) includes retries
   and restarts on either side of the manifest commit.
2. **Placement.** Forest Clearing → Landmarks at X −5, Z 3 previously allowed an overlapping sphere with an offset.
   [World Builder](../../apps/editor-host/src-tauri/src/editor/world_builder/plan.rs) now delegates support and
   exclusions to [engine-core](../../crates/engine-core/src/editor/world_builder/support.rs). Solid exclusions use
   transformed collision bounds. Triggers do not reserve their volume.
3. **Save All.** Editing an assigned crosshair HUD or Controls Graph now enables the
   [toolbar](../../apps/editor/src/app/modules/editor/workspace/workspace-toolbar/workspace-toolbar.ts).
   The existing draft services publish to the asset catalog and individual JSON files. Per-file reporting covers
   validation errors, conflicts and retries. The manifest retains the assigned asset ID.
4. **Rivers.** Crossroads → Generate World → 3D Preview previously issued no water draws.
   [Review](../../apps/editor-host/src-tauri/src/editor/world_builder/review.rs) preserves water, stages recipe
   and pattern dependencies via [WorldAssets](../../crates/runtime/src/assets/project_assets/world_builder.rs),
   and validates the preview using the same water preparation as the saved scene.
5. **Lights.** Deactivating a light's parent now changes [Game Builder](../../crates/engine-core/src/editor/game_builder.rs)
   readiness. Review proposes one active daylight and preserves the inactive hierarchy through save and export.
   The existing [runtime](../../crates/runtime/src/scene/render.rs) and Vulkan lighting path need no format changes.

## Where an action goes

The Angular editor queues ordinary commands with a workspace generation and expected revision.
[EditorService.execute](../../apps/editor/src/app/core/editor/editor.service.ts#L1017) calls
[Tauri](../../apps/editor-host/src-tauri/src/commands/editor.rs#L279).
[Bridge](../../crates/bridge/src/editor.rs#L1) exposes typed commands, receipts and snapshot or delta replies.
[Engine](../../crates/engine-core/src/engine.rs#L230) checks revision and command validity, mutates the editor session
and journals changes. Rendering observes the current session. Saving serializes the authored documents separately.

| Action | Route and output |
| --- | --- |
| New Project → Crossroads | [Project setup](../../apps/editor/src/app/modules/project-setup/project-setup.ts#L154) → [create_project](../../apps/editor-host/src-tauri/src/commands/project.rs#L341) → [temporary blank project and both builders](../../apps/editor-host/src-tauri/src/editor/crossroads.rs#L61) → [Expedition](../../crates/gameplay-catalog/src/lib.rs#L45). The tested template had 238 entities, four terrain tiles and one river recipe. The World Builder preset alone builds the setting. |
| Build Essentials | [Review and apply](../../apps/editor/src/app/modules/editor/workspace/game-builder/game-builder.ts#L355) → [builder request](../../apps/editor/src/app/core/editor/editor.service.ts#L523) → [host rechecks preview hash](../../apps/editor-host/src-tauri/src/editor/game_builder.rs#L228) → [core commits one edit](../../crates/engine-core/src/editor/game_builder.rs#L327). Player, camera and map go to the scene. Project input goes to the manifest. |
| Generate World | [Preview, poll, apply](../../apps/editor/src/app/modules/editor/workspace/world-builder/world-actions.ts#L240) → [host plan](../../apps/editor-host/src-tauri/src/editor/world_builder/plan.rs#L352) → [core generation](../../crates/engine-core/src/editor/world_builder/generate.rs#L257) → [publish assets and ownership record](../../apps/editor-host/src-tauri/src/editor/world_builder.rs#L248). Save the changed scenes to persist `organization.world_revision`. Water uses [runtime model preparation](../../crates/runtime/src/scene_io/water.rs#L17) and a [Vulkan water pass](../../crates/renderer/src/vulkan/frame/recording.rs#L769). |
| Drag a transform handle | Native pointer movement goes directly through [viewport interaction](../../apps/editor-host/src-tauri/src/viewport_interaction/authoring.rs#L106) → [SetTransforms](../../crates/engine-core/src/editor/operations.rs#L186) → [one history patch on release](../../crates/engine-core/src/editor/transaction.rs#L20). [Runtime synchronization](../../crates/runtime/src/scene/synchronization.rs#L56) updates the affected transforms. Save writes `entities[].transform` in the scene. |
| Apply Lighting | [Inspector](../../apps/editor/src/app/modules/editor/workspace/scene-actions/scene-environment-inspector.ts#L270) → [set_scene_lighting](../../crates/engine-core/src/editor/operations.rs#L152) → [scene JSON](../../crates/engine-core/src/scene_format.rs#L376) at `environment.lighting`. [Editor](../../apps/editor-host/src-tauri/src/viewport/windows/draw.rs#L717) and [Player](../../apps/game/src/scene_rendering.rs#L289) share [runtime exposure](../../crates/runtime/src/scene/render.rs#L652), [metering and display composition](../../crates/renderer/src/vulkan/frame/recording.rs#L332). |
| Assign a HUD | [UI Editor](../../apps/editor/src/app/modules/editor/workspace/ui-editor/ui-editor.service.ts#L156) → [publish UI file and catalog entry, then assign ID](../../apps/editor-host/src-tauri/src/commands/editor/ui_document.rs#L81) → `project.json.game_hud` or `game_pause_ui` on project save. [Runtime](../../crates/runtime/src/game_ui.rs#L294) resolves the document and draws the overlay after exposure. |
| Play or export | [Play](../../crates/engine-core/src/editor/play.rs#L5) starts from the active in-memory scene. [Export](../../apps/editor/src/app/modules/editor/workspace/project-build/project-build.ts#L146) checks [saved fingerprints](../../apps/editor-host/src-tauri/src/editor.rs#L598), [stages and installs](../../apps/editor-host/src-tauri/src/commands/editor/build.rs#L158) through [compiler](../../compiler/src/export.rs#L249). [Player](../../apps/game/src/main.rs#L1527) loads the adjacent manifest and project startup scene. |

The tested projects used manifest schema 3. Resolve `startup_scene_id` through `scenes[].id` and load
`assets/<asset_path>` for the schema 8 scene. Resolve component asset IDs in `assets/asset-catalog.json`.
The viewport [prepares draw objects](../../apps/editor-host/src-tauri/src/viewport/windows/draw.rs#L800),
then the renderer [records indexed draws](../../crates/renderer/src/vulkan/frame/recording.rs#L754),
[submits](../../crates/renderer/src/vulkan/frame.rs#L646) and [presents](../../crates/renderer/src/vulkan/swapchain.rs#L290).

## Two follow-up fixes

1. **Rust script isolation.** [Assets → New Rust Script](../../apps/editor/src/app/modules/editor/workspace/assets-panel/asset-authoring.ts#L251)
   calls [Tauri](../../apps/editor-host/src-tauri/src/commands/editor/asset_authoring.rs#L585) to save
   [source and catalog identity](../../crates/runtime/src/assets/project_assets/script.rs). An unattached
   `behavior.rs` with `missing_symbol()` used to prevent Play. Each [Play run](../../crates/engine-core/src/editor/play.rs#L19)
   now [captures the sources](../../crates/gameplay-catalog/src/project_scripts.rs#L59) and
   [resolves registrations](../../crates/engine-core/src/simulation_session/object_scripts.rs#L124)
   once per script on first enabled use, before checking attachment settings. [Prefab preparation](../../apps/editor-host/src-tauri/src/viewport/windows/play.rs#L382)
   releases the document lock before invoking the compiler or allocating Vulkan resources. Stop discards
   runtime state. [Export](../../compiler/src/dependencies.rs#L364) still validates saved references,
   including disabled attachments, and omits unreferenced source and Wasm. Packaged scripts retain
   fingerprint and ABI checks. The scene stores the script ID, and the manifest retains its scene reference.
2. **Inactive parent colliders.** [Inspector → Active](../../apps/editor/src/app/modules/editor/workspace/scene-editing.service.ts#L248)
   changes the parent only. [Generate World](../../apps/editor-host/src-tauri/src/editor/world_builder/plan.rs#L235)
   pairs world matrices with [effective activation](../../crates/engine-core/src/scene_data/activation.rs#L19)
   for protected objects, spawns and support. [Navigation](../../crates/engine-core/src/editor/world_builder/routes.rs#L24)
   and its [source digest](../../apps/editor-host/src-tauri/src/editor/world_builder/changes.rs#L206)
   use the same hierarchy. Changing an ancestor alone can invalidate a cached route. The child stays
   locally active and preserves its collider, parent ID and offset through save, Play and export.

## Remaining release work

The local installer verification for 0.1.200 covers `e24ab84` before the fixes. The test package reports
0.1.0, has four unsigned executables and has no update channel. Build the reviewed revision with a higher version
using the [Windows packaging script](../../apps/editor-host/build-windows-release.ps1). Decide whether to distribute
signed executables and enable a separately signed update channel. Run the [Release suite](../../apps/editor-e2e/run-windows.ps1#L150)
on the candidate and verify clean installation, upgrade from 0.1.200, old projects and saves, rollback and uninstall
on an isolated profile per the [checklist](../../docs/testing.md#L113). The Cinder Oath ZIP has separate gates.
The bundled [walking instructions](../../docs/editor-workspace.md#L174) and [saving guide](../../docs/project-lifecycle.md#L194)
need a separately authorized update. The help sources and developer site were left unchanged.

## Follow-up verification on 2026-12-16

- `python -B test_all.py` passed all five groups. Rust workspace tests reported 2,174 passed and 44 ignored.
  Editor Angular passed 1,223 tests and Admin passed 17. Python ran 167 with one skipped.
- Focused runs passed 44 World Builder tests, two script draft checks, five [script](../../compiler/tests/rust_script_package.rs)
  and UI packaging tests including opt-in Wasm builds, and eight opt-in Vulkan checks. Coverage includes a
  child listed before its ancestors, toggling a parent on, off and on again, a delayed prefab spawn using
  the original source and a subsequent run rejecting the broken source before installing the spawn.
- Built the standard x64 Editor and bundled Player with `build-windows-release.ps1 -PortableOnly -Offline`.
  All nine [script](../../apps/editor-e2e/script-check-qualification.test.mjs),
  [World Builder](../../apps/editor-e2e/world-builder.test.mjs) and
  [navigation](../../apps/editor-e2e/navigation-qualification.test.mjs) desktop cases passed. Both newly
  reproduced defects were exercised through native UI, Tauri export, Vulkan and independent Player startup
  with the source project moved offline.
- Unattached source and Wasm were absent from the unused export. Attaching the broken script gave
  `behavior.rs:1` diagnostics in Play and Export without changing project files or leaving a partial export.
  Correcting it moved the cube to (0.5, 0.25, 0) in Play. The exported scene retained the same script ID.
  For Forest Clearing the active sphere blocked both direct and offset placements. Disabling its parent
  allowed the crate at (−5, 0, 3). The independent trigger detected the crate and the inactive solid had no contacts.
  Both saved and exported scenes contained the same parent and child flags, offset and 755 navigation cells.
- Windows Core passed 45 of 49 cases in the full run. Windows denied foreground focus for four cases.
  All four passed with the disposable Editor activated on targeted retries. One Surface Snap retry also
  timed out on the combined drag before passing in isolation. The tests kept their original assertions.
  The 600-second Release soak and installer lifecycle remain separate release checks.
- `git diff --check` and Node syntax checks passed. Changed Rust lines matched rustfmt. Six touched
  files still have earlier formatting differences outside these changes.
- Removed `target/isolation-20261216` and verified its absence. Changes remain local and unstaged.

## Original five-fix verification

- `python -B test_all.py` passed all groups. Rust reported 2,170 passes and 44 ignored. Editor Angular passed
  1,223 tests and Admin passed 17. Python ran 167 with one skipped. Eight additional opt-in renderer and runtime
  Vulkan checks passed. An unrelated Material Graph test mock now handles both preview and Apply.
- Built stock portable Editor and Player offline. All 12 desktop cases across Game Builder, Game UI, save and
  export, and World Builder passed. Tests cover real file conflicts, restart, export with source offline,
  HUD interaction in Play, and one Vulkan water draw in both preview and the applied scene.
- [Windows Core](../../apps/editor-e2e/required-cases.mjs) passed 44 of 49 cases on the first run. All five
  failed cases passed on a targeted rerun after scoping the active-scene picker and retrying native input.
  The soak test received the same picker fix. Its 10-second precheck passed. A single full Release run including
  the 600-second soak remains outstanding.
- Lighting and exposure parity with Player passed. The separate water motion test captured Editor motion but
  Windows denied Player foreground focus even on retry. The Computer Use session expired during the focus check.
  Rerun `water-authoring-qualification.test.mjs` in a dedicated interactive session before claiming Player motion parity.
- Removed the task-owned `target/fix5-20261215` directory and verified its absence. Only source, tests and this handoff remain.
