# Game creation tools

2026-12-30 · main · base 3aeea64f. Initial implementation pushed to origin/main at a7a2c20f. Follow-up changes are on main alongside this note.

## Goal and status

Move reusable work from the Shader Magician experiment into stock project gameplay, editor authoring and export. Keep the original game untouched. Partial implementation of M01–M13. Acceptance requires each authoring workflow, native Play and standalone runs including travel, save, retry and completion.

## Implemented

- Compiler, bridge, gameplay-catalog and script crates discover nested modules and support SDK v2 alongside compiled v1 games.
- Engine core, runtime, headless, Editor host and Player support pointer samples and targeting, collision queries, character stance and accepted movement, typed state, spatial events, screens, effects and named arrivals.
- Angular Game Builder edits targeting, variables, events, entrances, screen references and effect cues. Inspectors cover gameplay state and budgets, controller settings, perception candidates and undoable path placement.
- Generate a new project with `node examples/project-gameplay/lantern-meridian/generate.mjs <new-directory>`. Woodland, Workshop and Observatory exercise crouching, blocked targeting, custom audio, restoration and travel through project-owned Rust.

## Follow-up integration

- Paused Play can advance one fixed tick through the toolbar. Gameplay inspection shows committed aim contacts, input priority, support slope and normal. Screen-specific action mappings use the highest priority overlay. The latest overlay wins ties.
- The UI editor repeats editable subtrees in rows, columns or rings. The effect timeline scrubs one event using neutral material values. Navigation edits two-point patrols. Named paths are stored locally and have versioned JSON exchange.
- Gameplay adds save key migrations, checkpoint retry, camera blends, wall clearance for held grips, and deterministic audio variations. An explicit retry can reload the current scene with a new generation. Ordinary travel still rejects self-targets.
- The headless runner accepts --playtest-output with --project and --replay to record a stock portable trace from a packaged project. The reference route adds same-scene reload, an eight-second failed encounter and cross-scene recovery. Press R to retry after the first checkpoint.

## Verification

- Focused compiler, controller, collision, audio, Angular inspector and Game Builder checks passed. The latest Angular run passed all 15 tests in the settings, monitor, perception and path suites. Browser contrast and physical audio device behavior need separate checks.
- `python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/verify.mjs` supports a prebuilt debug directory as an optional argument. Source, absolute pointer, staged source-offline replay, revisit and restart passed with named travel.

- Native verification passed with the production Angular bundle and debug custom-protocol Editor and Player builds. The frontendDist override must be relative to apps/editor-host/src-tauri. The native.mjs fixture checked the first objective and draw, live script budget, clean Stop, unchanged authored files, export and source-offline Player startup. Vulkan reported a missing external Epic overlay manifest and Galaxy layer naming warnings.
- Final focused Rust checks passed for 11 gameplay library tests, 7 gameplay_limits tests including legacy modules and saved entrances, 6 playtest trace tests and one normalized pointer test. Full workspace and release qualification pending.

- Integrated Angular verification passed 108 tests across 13 suites. The engine library passed 254 tests with three ignored, plus 43 controller, 12 engine API and six gameplay query tests. The route also passed overhead pointer targeting with both projections and aspect ratios 1 and 2. One debug packaged headless run including process launch, file I/O and trace export took 2440 ms on this Windows machine. This is not a frame-time measurement.

- Native integration passed with the Angular production bundle and debug custom-protocol builds. Pause and Step, budget and targeting inspection, clean Stop, export and startup passed. Both the exported Player with source offline and Editor replay completed 864 ticks through nine transitions. This included retry in the active Workshop, defeat in Observatory, restoration from Workshop and a completed revisit. A fresh Player process replayed 60 ticks after loading the saved ending without rewriting the checkpoint. Original source documents were byte-identical.
- Gameplay library, checkpoint migration and gameplay_limits passed all 23 tests including normally ignored Wasm builds. Player checkpoint tests passed 2/2. Runtime playtest passed five with one ignored. The presentation fixture passed source and staged checks of material packaging, weather cues and invalid inputs.

## Remaining acceptance work

- Complete the original authoring scenarios for a runtime data-driven inventory and radial selector, reusable effect assets, cancellation, accessibility alternatives and audio lifecycle controls. Current list and ring generation creates independent widgets. The timing preview is separate from the scene renderer.
- Qualify full viewport diagnostics and rig previews, encounter policies beyond shuttle patrols, spline editing and general automation for generated geometry. The held-grip ray is an approximation for wide meshes.
- Run native visual and audio qualification of the new authoring panels, reflection and weather fixture, and release performance measurements. Headless presentation checks cannot establish pixel or device behavior. Next run the generated fixtures with a release Editor and Player and compare the route and rendered frames.
