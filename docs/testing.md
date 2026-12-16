# Testing and validation

From the repository root, install the dependencies described in [setup](usage.md) and populate the locked Cargo
dependency cache. Use a separate location with available space for Cargo targets, native test output and release
artifacts.

## Run the standard checks

```powershell
python test_all.py
npm.cmd test --prefix docs-site
```

The repository runner executes offline, locked Rust workspace and doc tests, the Angular Editor and Dashboard
suites, and Python tool tests. It continues through failing suites and reports a nonzero exit status on failure.
The documentation check builds the guide pages and tests navigation, local links, search and diagrams.

To check one change while iterating, select its nearest suite.

```powershell
cargo test --locked --offline -p runtime --test editor_session_api
cargo test --locked --offline -p app --lib commands::project
npm.cmd --prefix apps/editor test -- --watch=false
npm.cmd --prefix apps/editor run check:production
python -B -m unittest tests.test_launcher tests.test_launcher_processes -v
```

Editor tests exercise Angular controls and their native command contracts with an injected or mocked transport.
Core and Runtime tests exercise scene validation, history, picking and shared gameplay. The production check
verifies that the web assets compile within the editor's bundle budgets. Launcher tests cover command mappings,
dependency and port checks, and Windows process ownership. They use mocks and short-lived child processes.

## Authored format checks

After changing a [project manifest](project-lifecycle.md#project-format-and-scene-identity),
[scene or authored asset](scene-persistence.md), check the readers and the examples that use them.

```powershell
cargo test --locked --offline -p engine-core --test project_api --test components_api --test authored_clip_api
cargo test --locked --offline -p runtime --test scene_format_api
python -B -m unittest discover -s tests -p test_authored_formats.py
```

The Rust cases distinguish the Editor projection from the component records stored on disk. The Python
checks cover the shipped examples, stable clip key IDs, catalog byte counts, SHA-256 digests and pinned
references. Replay files have their own versioning.

## Headless replay

Use `engine-headless` to validate project loading and exercise shared gameplay on the CPU. Run the installed
binary with `--help` for its replay arguments, or run its integration suites from the checkout.

```powershell
cargo test --locked --offline -p engine-headless --test camera_replay --test animation_replay
```

Compare replay hashes within the scope named in each report. The project and render-scene hash covers a
different state projection from the native-component hash. Check the saved source and the staged project
with the same replay when changing packaging or asset identity.

## Runtime material checks

Check [shared definitions](graphics-and-assets.md#shared-material-definitions), publication of
asset revisions, dependency validation, [Timeline cues](editor-workspace.md#reuse-a-timeline) and
the script command decoder. The final test compiles a project script and requires the Rust
`wasm32-unknown-unknown` standard library.

```powershell
cargo test --locked --offline -p engine-core --lib material::definition
cargo test --locked --offline -p runtime --test material_assets
cargo test --locked --offline -p compiler --test material_asset_package
cargo test --locked --offline -p engine-core --test sequence_api material_
cargo test --locked --offline -p engine-script-runtime --lib saturation_packets
cargo test --locked --offline -p gameplay-catalog --lib wasm_saturation -- --ignored
```

When checking a packaged build, assign the same material to static meshes in two scenes. Override
one value and edit the shared default. Verify inheritance, reset and save/reopen in both scenes.
Compare the exported materials and PNGs to the reviewed source hashes, then launch the Player from
an unrelated working directory with the disposable source unavailable.

Use these focused tests for [surface parameters](graphics-and-assets.md#surface-parameters).
The last two commands require a Vulkan 1.3 device and the validation layers. They check independent
instance values, displacement, dissolve and shadow coverage, transparency ordering and emission
before bloom. The `surfaces::` cases cover [solid height changes](crates/runtime/README.md#surface-height-changes),
including collision, navigation, rollback and displaced bounds.

```powershell
cargo test --locked --offline -p engine-core --test gameplay_events_api materials::
cargo test --locked --offline -p engine-core --test gameplay_events_api surfaces::
cargo test --locked --offline -p renderer --lib instance_vertex_stream_layout
cargo test --locked --offline -p renderer --lib saturation_is_per_instance -- --ignored
cargo test --locked --offline -p renderer --lib surface_controls_match_shadow -- --ignored
```

The headless report includes `native_components.materials` when runtime overrides exist. Entries are
ordered by entity key and then by the declaration order of `MaterialFloat`. Each override has
its own record with the sampled value under the parameter ID, generation, endpoints, start tick and duration.
The random world identifier is excluded. Count elapsed ticks from the material action, one step after
the accepted sensor press. A transition from zero to one over 120 ticks reaches `0.5` at offset 60.

To compare a source project with its staged export, set `GAME_ENGINE_EDITOR_E2E_ROOT` to a disposable
absolute output directory and `GAME_ENGINE_MATERIAL_TEST_BIN` to the folder containing matching
`compiler` and `engine-headless` binaries. For the desktop cases on Windows, also set
`GAME_ENGINE_EDITOR_E2E_PACKAGE` to the standard packaged Editor folder and
`GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH` to the Vulkan screenshot layer directory.

```powershell
node --test --test-concurrency=1 apps/editor-e2e/runtime-material-qualification.test.mjs
```

Check each case's skip status. The replay cases compare exact simulation observations and check
restart for imported and shared materials, including texture contribution. The desktop cases
exercise the Inspector and sample
reference colors in Editor Play and a separately launched exported Player with its disposable source
moved offline. Pixel samples establish the visible result, while replay establishes the tick at
which a particular parameter value is reached.

## Material effect checks

Check [expression types and binding limits](graphics-and-assets.md#material-effects) before
testing the preview. The renderer test requires Vulkan 1.3 and validation layers. It checks two
programs sharing a draw and verifies that invalid updates preserve the previous programs.

```powershell
cargo test --locked --offline -p engine-core --lib material::effect
cargo test --locked --offline -p engine-core --test shader_graph_api
cargo test --locked --offline -p bridge --test material_effects_api
cargo test --locked --offline -p renderer --lib material_effects_share_a_draw -- --ignored
```

With the [Windows desktop settings](#runtime-material-checks) configured, run
`node --test --test-concurrency=1 apps/editor-e2e/material-effect-qualification.test.mjs`.
Check preview recovery after invalid wiring and rejection of a ninth bound variant before a
shared definition changes on disk. The [shader graph case](authoring-objects.md#build-a-shader-graph)
adds a subgraph, undoes and redoes the edit, then reopens the project and compares the saved
graph with the reloaded definition.

## Scene post-processing checks

Run the [scene post-processing](graphics-and-assets.md#scene-post-processing) schema and editor
command tests first. The last two commands require a Vulkan 1.3 GPU and validation layers. They
check grading, bloom, overlays, the sky, a box probe and moving geometry in a planar reflection.

```powershell
cargo test --locked --offline -p engine-core --test post_process_api
cargo test --locked --offline -p engine-core --test gameplay_events_api lights::
cargo test --locked --offline -p renderer --lib post_process_grades_the_world -- --ignored
cargo test --locked --offline -p renderer --lib reflections_resolve_sky -- --ignored
```

With the [Windows desktop settings](#runtime-material-checks) configured, run
`node --test --test-concurrency=1 apps/editor-e2e/post-process-qualification.test.mjs`.
Check that all six cases ran. The first two save a grayscale profile through the Inspector and compare three
samples in Play with the exported Player after moving the disposable source offline. The second
case also checks [local saturation masks](graphics-and-assets.md#local-saturation-masks) in both
views. One mesh retains color throughout. The other retains color at the center with gray edges.

The third case changes a light and resizes a solid in Play. It samples the raised area, the original
surface and the [planar reflection](graphics-and-assets.md#reflections) in both applications.
Allow the harness to focus the exported Player so its simulation advances before capture.
The fourth case compares a base-color inversion and a UV blend in Play and the exported Player.
The fifth exercises a time-dependent material. The sixth renders two graph materials, one
using a reusable inversion subgraph and the other using an exposed color in a UV blend.

## Orbit camera obstruction checks

```powershell
cargo test --locked --offline -p engine-core --lib camera_probe_math_tests
cargo test --locked --offline -p engine-core --test orbit_camera_schema_api --test orbit_camera_runtime_api
cargo test --locked --offline -p engine-core --test orbit_camera_obstruction_api --test camera_preview_api
cargo test --locked --offline -p engine-headless --test cli orbit_obstruction_replay
```

The camera suites check loaded settings, fixed-step movement, camera traces at the near-plane corners,
blocking and recovery, scene replacement and transactional rollback. Use a visible scene to evaluate
framing and response at different window sizes. [Orbit camera settings](timing-input-camera.md#orbit-camera-obstruction).

## Desktop and release acceptance

Run the native aggregate on a Windows development machine with Vulkan available. Set
`ENGINE_QA_TEMPLATE_ROOT` to an existing directory outside the checkout, such as
`D:\Builds\editor\qa-native-template`, for copied-template compilation.

```powershell
python test_all.py --native
```

This adds native initialization, prepared project compilation, hidden Vulkan rendering and scene save/reload. Use the
[Windows quickstart](windows-editor-quickstart.md) to build and install the Editor on a Windows test
machine. Exercise New, Open, Edit, Save, Play, Stop and Export Game…. Launch the exported Player from a
separate working directory and check focus, physical input, displayed frames, audio and termination.

## Builder and launcher checks

Run these focused checks for [Crossroads](windows-editor-quickstart.md#play-crossroads) from the repository root.

```powershell
cargo test --locked --offline -p gameplay-catalog --test expedition
cargo test --locked --offline -p game expedition
cargo test --locked --offline -p app --lib crossroads
```

These exercise quest progression, visibility, weather, save validation, local files, route checks,
design evidence and walkable buildings. The packaged test below covers the desktop workflow.

Run the offline update checks from the repository root on Windows. The suite creates a temporary
signing key and local fixture releases under the chosen output directory. It checks version rules,
damaged files, signature validation, incremental downloads and rollback.

```powershell
.\apps\editor-host\updates\tests\check.ps1 -OutputDirectory 'D:\Builds\update-checks'
```

For desktop coverage, use the [Windows package](windows-editor-quickstart.md#1-build-the-installer),
a Vulkan driver and Node.js with WebSocket support. Set the demo flag to `1` for a demo package,
or `0` for a standard build. Choose a new disposable fixture folder.

```powershell
$env:GAME_ENGINE_EDITOR_E2E_PACKAGE = 'D:\Builds\editor\Editor'
$env:GAME_ENGINE_EDITOR_E2E_ROOT = 'D:\Builds\builder-checks'
$env:GAME_ENGINE_EDITOR_E2E_DEMO = '0'
$cases = @(
    'apps/editor-e2e/crossroads.test.mjs'
    'apps/editor-e2e/project-plan.test.mjs'
    'apps/editor-e2e/game-builder.test.mjs'
    'apps/editor-e2e/world-builder.test.mjs'
    'apps/editor-e2e/input-feedback.test.mjs'
    'apps/editor-e2e/release-profile.test.mjs'
)
node.exe --test --test-concurrency=1 @cases
```

The input and feedback case changes a conditional gamepad binding and project and scene mix levels.
It checks the reopened files, WAV preview bytes, exported assets and rejection of unsupported formats
without overwriting the files.

The Crossroads case checks both design documents, gameplay evidence, Play and Stop, day length,
Undo and an independent export. Player smoke restores a checkpoint in memory. For a disk check, talk
to Mira, collect timber, press **F5**, quit and launch the same export. Press **F9** and open the
pack with **I**. Verify the player position and timber, finish the quest and restart with **F10**.

Check that preview leaves the scene unchanged, a reviewed change applies, a village can run gameplay
checks and an exported Player starts with the source offline. Separately exercise installation, upgrade,
rollback and uninstall on a clean Windows test profile with the intended [release channel](apps/editor-host/README.md#windows-launcher-and-updates).

## Core 3D authoring checks

Check inherited Prop changes, cross-scene references, solver bindings, surface navigation and path following
with the focused CPU suites.

```powershell
cargo test --locked --offline -p engine-core --test prefab_variant_structure_api --test scene_transfer_references_api
cargo test --locked --offline -p engine-core --test rigid_body_scene_api --test npc_navigation_api --test navigation_follower_api
```

For Windows desktop checks, use a current portable Editor with its matching `release/player/game.exe`,
a working Vulkan installation, Node.js with WebSocket support, and Python 3. Set both paths to absolute
locations. The fixture root should be a new disposable folder. Keep the desktop available for native
keyboard and file picker input. Run from the checkout root.

```powershell
$env:GAME_ENGINE_EDITOR_E2E_PACKAGE = 'D:\Builds\editor\Editor'
$env:GAME_ENGINE_EDITOR_E2E_ROOT = 'D:\Builds\core3d-checks'
$cases = @(
    'apps/editor-e2e/prefab-variant.test.mjs'
    'apps/editor-e2e/prefab-variant-recovery.test.mjs'
    'apps/editor-e2e/rigid-body-authoring.test.mjs'
    'apps/editor-e2e/hinge-authoring.test.mjs'
    'apps/editor-e2e/navigation-qualification.test.mjs'
    'apps/editor-e2e/glb-pack-authoring.test.mjs'
    'apps/editor-e2e/additive-scene-authoring.test.mjs'
    'apps/editor-e2e/runtime-additive-scene.test.mjs'
)
node.exe --test --test-concurrency=1 @cases
```

Check the runner's skipped count. The variant recovery case checks that the base file stays unchanged.
The GLB case exercises a partial failure and retry with both Scene and Prop references. The navigation
cases compare movement in Play and exported replay. The additive cases check one Undo across two drafts
and a shared input action loading and unloading two regions in the Editor and exported Player.

## Scene routes, Timelines and streamed regions

From the repository root, run the CPU suites for route activation and stale candidates, Timeline cues and
bindings, additive region ownership, and sampled large-coordinate precision.

```powershell
cargo test --locked --offline -p engine-core --test scene_flow_api --test sequence_api --test world_regions_api --test world_region_precision_api --test region_navigation_api
cargo test --locked --offline -p runtime --lib world_streaming
npm.cmd --prefix apps/editor test -- --watch=false --include src/app/modules/editor/workspace/scene-flow/scene-flow.spec.ts
python -B -m unittest discover -s tests -p 'test_measure_scene*.py'
```

On Windows with Vulkan, run each ignored native test in its own Cargo invocation. Set `ENGINE_SCENE_FLOW_EVIDENCE`
to a writable directory to keep the generated fixtures and grid report. Optionally set `ENGINE_SCENE_FLOW_COMPILER`
to a built compiler executable to exercise staging before the hidden Player test.

```powershell
$env:ENGINE_SCENE_FLOW_EVIDENCE = 'D:\Builds\scene-flow-evidence'
cargo test --locked --offline -p game --bin game cinematic_routes_and_seamless_regions_reach_a_presented_frame -- --ignored --nocapture
cargo test --locked --offline -p game --bin game larger_native_world_keeps_region_resources_bounded -- --ignored --nocapture
```

These tests drive the native Player in a hidden window and check presentation, route and Timeline behavior, and
repeated region residency. Set `ENGINE_SCENE_FLOW_DRAIN_CHECKPOINTS=1` for a comparison run that waits for each
checkpoint draw outside the update timer. The report records checkpoint draw and wait durations and the region
changes in its slowest update. Use a visible exported Player to check how a route feels during normal input, audio
and presentation, and repeat on the intended hardware.
[Interpret load and streaming measurements](performance-baseline.md#scene-switch-and-streaming-measurements).

## Object authoring and Agent package acceptance

1. Build the Editor. Check the packaged Player, `release/agent/authoring-agent-worker.exe`,
   `release/agent/bundle.json` and the `release/agent/engine-help` folder.
2. Open a copy of `apps/headless/tests/fixtures/agent-context-workshop/project.json`. In North select
   the standalone Signal Cap. Open **Agent**, pin the object, and choose its mesh attachment under
   **Question options → Ask about**.
3. With model configuration unset, ask how to change its material. Verify **Sources**, **Show Object** and
   **Open Component Editor**. Select the Signal Cap under the Gate Prop in South and verify its address.
4. Change projects during a request. Check the pinned target, citations and conversation belong to the
   current workspace.
5. To check streamed answers, start the Editor with `ENGINE_AGENT_OLLAMA_MODEL` and an available local
   model. Set `ENGINE_AGENT_OLLAMA_PORT` for a different loopback port. Verify **Stop**, responsiveness,
   and the authored Save and Undo history during the request.

[Inspector and Agent](editor-workspace.md#inspector-and-agent).
