# Game creation tools

2026-12-31 · main · follows b1258578

Lantern Meridian is a three-area project built with the stock editor, script SDK and Player. Generate a copy with `node examples/project-gameplay/lantern-meridian/generate.mjs <new-directory>`. The Shader Magician checkout is separate and unchanged.

## Milestone coverage

| Milestone | Authoring workflow and evidence |
| --- | --- |
| M01 | Nested Rust gameplay modules, deterministic packaging, script diagnostics and v1 compatibility. The reference game splits regions and screen handling across files. |
| M02 | Configure camera targeting, masks and screen-specific actions in Game Builder. The Workshop replay tests an obstructed lens, reticle, absolute pointer, two aspect ratios and both overhead projections. |
| M03 | Declare persistent or temporary typed values, runtime integers and spatial events. The inventory and focus position survive reload. Event history stays out of checkpoints. |
| M04 | Character settings cover crouch, step height, slope, jumping and accepted motion. Woodland uses the controller body to cross two sensors and crouch beneath the trunk. |
| M05 | Pause and step in Play. Inspect the script budget, committed variables, active input ownership, recent events and hit data. Scene view with Colliders enabled shows movement, ground support, blocking bounds, targeting and held grip lines. |
| M06 | UI documents support named pages, editable repeats, priority overlays and scalar or list bindings. Try M for menu, I for inventory, B for the book, E to advance, V for the quarter-speed compass, pointer or F to select, E to confirm, Q to dismiss and Escape for pause. |
| M07 | Game Builder supports reusable JSON cue sets, preview, scrubbing, repeat intervals, stop events and reduced-motion variants. Cue actions cover spatial audio, particles, material changes, light, animation, visibility, FOV and widget runtime values. Preview uses neutral material values. Check live scene effects in Play. |
| M08 | The Woodland lantern uses the first-person camera and first_person_held binding. The Observatory blends to a second camera. Grip clearance samples a ray with a margin, so wide attachments may still intersect edges. |
| M09 | Audio sources support project events, deterministic variations, loop start and stop, fades and distance-based grounded steps. Select a support collider or use a per-actor fallback. Sustained sounds keep the initial emission position. |
| M10 | Inspect routes and named entrances, edit save IDs, versions and direct key migrations, and place restored objects before presentation. R retries from the last checkpoint. The route includes both same-scene and cross-scene retry. |
| M11 | Perception volumes, patrol presets and Build encounter create editable state machines with activation, delay, response and reset. Hiding a mesh leaves its patrol running. The Woodland wards use one project behavior with independent sensors, attack clocks and positions. |
| M12 | Arrange along path previews editable splines. Generate along path creates obstacles, level wall segments, landmarks or triggers through validated editor transactions. Regeneration updates transforms for the exact selected keys with unchanged kind and count. The current workspace remembers 64 runs. Named paths support local storage and JSON exchange. Undo preserves registered reusable primitives. |
| M13 | The presentation fixture isolates planar reflection and weather, verifies material bindings and timed weather cues, tests invalid inputs and compares native Vulkan frames. |

## Verification

- Rust workspace passed 2,361 tests. The separate gameplay library and limits run passed 21 tests including opt-in Wasm checks. Angular passed 1,362 tests in 159 files with four workers.
- Run `verify.mjs` and `presentation.mjs` in the example directory through `python -B scripts/feature_build.py run node` with an absolute binary directory argument. For native comparisons add `--render` to presentation and configure GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH. At 1600 × 900, reflection changed 95,979 pixels and weather changed 302,400 pixels in the ground sample. The last GPU samples were 0.21–0.25 ms. These samples do not establish a frame budget.
- Native tests use the isolated package and root variables from apps/editor-e2e. Run `authoring.mjs` to check spline generation, colliders, stable regeneration and undo. Run `native.mjs` with the binary directory to check Game Builder, Play, budget, Step, Stop, export, offline Player, replay and cold reload. The original project files are compared byte for byte.
- Windows silent PCM checks passed with zero underruns and zero clipped samples. The 16-voice debug mixer measured p95 of 0.196 ms dry and 0.210 ms in an obstructed room. No subjective listening assessment was performed.
- A release packaged headless route with process launch, I/O and trace export took 477 ms locally. Native replay advances on the game clock. These measurements are local baselines.
- The native Editor and exported Player completed 912 ticks and nine transitions, including a revisit after completion. With the source moved offline the Player wrote one checkpoint with both inventory items. A fresh process restored the ending and advanced 60 ticks without rewriting the save. Native Editor replay matched the Player scene history and tick count.
- Native Vulkan camera routes matched headless at 1280 × 720 and 1920 × 1080. The practice-yard movement, jump, orbit and restart test and native particle batch test passed. Run each native event-loop test in its own process on Windows.
