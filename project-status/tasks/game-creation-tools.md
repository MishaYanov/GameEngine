# Game creation tools

2026-12-30 · main · local work on 3aeea64f. The checkpoint contains pre-existing work. The implementation is in the working tree. No shared branch or PR.

## Goal and status

Move reusable work from the Shader Magician experiment into stock project gameplay, editor authoring and export. Keep the original game untouched. Partial implementation of M01–M13. Acceptance requires each authoring workflow, native Play and standalone runs including travel, save, retry and completion.

## Implemented

- Compiler, bridge, gameplay-catalog and script crates discover nested modules and support SDK v2 alongside compiled v1 games.
- Engine core, runtime, headless, Editor host and Player support pointer samples and targeting, collision queries, character stance and accepted movement, typed state, spatial events, screens, effects and named arrivals.
- Angular Game Builder edits targeting, variables, events, entrances, screen references and effect cues. Inspectors cover gameplay state and budgets, controller settings, perception candidates and undoable path placement.
- Generate a new project with `node examples/project-gameplay/lantern-meridian/generate.mjs <new-directory>`. Woodland, Workshop and Observatory exercise crouching, blocked targeting, custom audio, restoration and travel through project-owned Rust.

## Verification

- Focused compiler, controller, collision, audio, Angular inspector and Game Builder checks passed. The latest Angular run passed all 15 tests in the settings, monitor, perception and path suites. Browser contrast and physical audio device behavior need separate checks.
- `python -B scripts/feature_build.py run node examples/project-gameplay/lantern-meridian/verify.mjs` supports a prebuilt debug directory as an optional argument. Source, absolute pointer, staged source-offline replay, revisit and restart passed with named travel.

- Native verification passed with the production Angular bundle and debug custom-protocol Editor and Player builds. The frontendDist override must be relative to apps/editor-host/src-tauri. The native.mjs fixture checked the first objective and draw, live script budget, clean Stop, unchanged authored files, export and source-offline Player startup. Vulkan reported a missing external Epic overlay manifest and Galaxy layer naming warnings.
- Final focused Rust checks passed for 11 gameplay library tests, 7 gameplay_limits tests including legacy modules and saved entrances, 6 playtest trace tests and one normalized pointer test. Full workspace and release qualification pending.

## Remaining acceptance work

1. Finish M02–M05 first. Add the resize and projection targeting fixture, input context priorities and remapping, viewport ray and ground diagnostics, slope and surface configuration, pause and step debugger, save migration and fault attribution.
2. Extend M06–M10 with reusable dynamic widgets and radial navigation, effect asset preview and scrubbing, camera blending and wall handling, audio variations and loop lifecycle, respawn policies and connection overview.
3. Finish M11–M13 with reusable patrol and encounter configuration, saved splines and regeneration via editor transactions, and separate reflection and weather fixtures. Measure reference game performance before setting budgets.
4. Run the entire route in stock native hosts including save, death, retry and cold reload. Headless equality and native startup each cover only part of this requirement.
