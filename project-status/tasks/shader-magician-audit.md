# The Shader Magician capability audit

17 December 2026 · Assessment complete locally · Engine implementation unassigned

The standalone game needs a route to shared gameplay, saves and custom controls in Editor Play and the exported Player. The audit covered local engine main at `376b97e1060f8e2c541434ff7cd3e850637697f2`, starting with a clean tree, 17 commits ahead of the local origin/main tracking ref at `01ee38f3`. The changes since that ref include the environmental clock and material APIs. Check the builder's revision before treating those as available. The installed Alpha and public release were not updated.

Game baseline is main at `3e237cc40811d55403b9b7d64970a51aea5ad9d5` in The Shader Magician repository. Local deliverables there are `.design/structure/engine-audit.md` and `.design/structure/sfx-sources.md`, linked from the design index, asset brief and next steps. They are local working files. Share the reports and matching engine revision with assignees. No engine implementation, published documentation, asset imports, commits or pushes accompanied the audit.

## First assignment for the runtime and compiler builders

Demonstrate a two-scene project using the same gameplay implementation in Editor Play, headless replay, compiler staging and a source-independent Player. An object interaction must update a second object, a HUD value and typed progress. Move to a second scene and back. Show the value persisted. Reject a bad target without partially applying the change. Supply a fixture, automated regression and host evidence.

Start with the project script contract in `crates/script-sdk/src/lib.rs`. Compare `crates/engine-core/src/simulation_session/gameplay.rs` and `crates/gameplay-catalog/src/lib.rs`. A test copy carrying only a new module ID failed both headless startup and compiler staging with an unsupported module error. Object script packaging did pass. Decide whether to expose the missing operations through project scripts or link project-owned code into custom hosts. Keep the game's rules outside generic engine crates.

## Independent follow-up assignments

| Team | Minimum proof |
| --- | --- |
| Input and simulation | Route wheel and cursor to gameplay, consume journal input while time advances, pause, skip, and run gameplay at 0.25× while the environment stays frozen. |
| Physics | Return nearest valid identity, distance, point and normal for FPS and overhead targeting. Reject occluded hits. Reuse projectile and obstruction internals where possible. |
| Character and camera | Show a foot-anchored crouch with stand-up clearance, sprint, wall-aware hands, stable aim and a crystal contact change on the Shift tick. |
| Storage and UI after the gameplay decision | Demonstrate a durable entrance restore distinct from Player startup restart, an interactive live journal, custom commands, mana and accessible settings. |
| Runtime and renderer | Test restoration before the first presented frame across different environment profiles. Skipping a cutscene can suppress its material cues. Derive durable restoration from progress. Verify a reflection-only bell with a proxy before requesting a renderer change. |
| Audio | Test keyed start/stop of loops. Current project audio requires canonical 16 kHz mono signed 16-bit PCM WAV up to 30 seconds. Check saturation under the 16 scene-voice limit in `crates/engine-core/src/scene_audio.rs`. |

## Reproduction and limits

Use an isolated Cargo target and temporary directory on D, with the Vulkan validation layer available. The audited run used locked offline Cargo, no incremental compilation and dev debug info disabled. The following are the focused suites, including opt-in coverage. Use a task-owned existing staging destination and a disposable game copy for the rejection probe.

```powershell
cargo build --offline --locked -p engine-headless -p compiler
cargo test --offline --locked -p engine-core --lib
cargo test --offline --locked -p engine-core --test game_progress_api --test game_session_api --test gameplay_modules_api --test scene_flow_api --test shader_graph_api --test post_process_api --test sequence_api --test particles_api --test character_controller_api --test typed_player_input_api --test projectile_api --test water_surface_components_api --test navigation_follower_api --test first_person_camera_api --test animator_graph_api --test collision_world_api --test game_input_api --test world_events_api --test trigger_runtime_api --test game_camera_api --test object_scripts_api
cargo test --offline --locked -p compiler --test audio_clip_package --test material_asset_package --test material_graph_package --test ui_document_package --test projectile_package --test character_package --test animation_package --test event_package
cargo test --offline --locked -p compiler --test ui_document_package -- --ignored
cargo test --offline --locked -p compiler --test rust_script_package -- --include-ignored
cargo test --offline --locked -p bridge --lib
cargo test --offline --locked -p engine-headless --test animation_replay --test event_replay --test character_replay --test camera_replay --test authoring_graph_replay
cargo test --offline --locked -p runtime --lib --test material_assets --test render_data_api --test simulation_api --test scene_format_api
cargo test --offline --locked -p runtime --lib -- --ignored --test-threads=1 native_runtime_initializes_and_reports_consistent_status occlusion_and_lod_route_camera_draws_and_keep_original_casters
cargo test --offline --locked -p renderer --lib --test lighting_api
cargo test --offline --locked -p renderer --lib -- --ignored --test-threads=1 --skip atmosphere_timing_by_quality_at_720p
```

840 selected tests passed, including 13 opt-in Vulkan checks. Compiler staging and 120 headless tick calls on both source and staged Main matched hash `bbe89b2b398d2a0f`. Both were idle with zero fixed steps. Staged Credits loaded empty. The standalone project validator and 405 local design links passed. No interactive Editor or windowed Player game parity, actual village, hardware target, screen-reader or listening test was established. First executable follow-up is the two-scene fixture above.
