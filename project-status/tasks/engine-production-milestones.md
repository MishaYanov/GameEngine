# Production engine milestones

Work started 2026-12-06 on local `main` at `50fca83c39357ecebfc17b7be5c31e6053e9fe73`, over the earlier world-design changes. This tracks the 17 production milestones from the castle audit. The live castle project and existing Windows installation are read-only. All new test work uses disposable projects and build outputs on D:.

## Scope and acceptance

| ID | Status | Evidence and remaining acceptance |
| --- | --- | --- |
| 01 | Verified for the recorded candidates and fixtures | The connected valley, Great Hall, and rear tower route matched 3,714 steps and 310 actor samples in both prior native hosts on the disposable raised-gate variant. The refreshed portable matched the original closed-gate and Great Hall cases in both hosts. Fresh headless playback from the original-scene archive matched all 49 marks and the project/render-state, camera, and native component hashes of the 3,724-step CPU script. A repeat from the pre-adjusted variant preserved route marks but had a different project/render-state hash. [Castle route](castle-release-qualification.md#route-and-collision) |
| 02 | Partial | Oriented boxes and compounds of up to 16 local boxes or spheres are authored in the Inspector. Shared narrow-phase movement, camera, overlaps, rain and interaction use the part geometry. On the refreshed Windows build, save/reopen and export preserved an authored arch and rotated wall. The actor crossed the arch at tick 107 and stopped against the wall. The independent Player matched all 216 steps and 19 sampled poses. Core tests cover a blocking jamb, rotated-roof rain collision, serialization, and budget exhaustion. General convex hull and solid triangle-mesh collision remain to be integrated into ordinary character collision and the Editor. [Geometry](../../crates/engine-core/src/collision/geometry.rs) · [Native report](D:/GameEngineProjects/engine-milestone-02-collision-20261206/refresh-final/collision-author-4hzTB8/collider-qualification-report.json) |
| 03 | Partial | Previous native traces cover a real stair ascent and jump/landing in both hosts. Existing camera, step, and slope fixture checks cover settings and mathematical behavior. The full route still needs visible camera-jolt, torch motion, and measured slope-boundary verification on the accepted release. [Castle route](castle-release-qualification.md#route-and-collision) |
| 04 | Partial | The Blender 5.3 prop-pack fixture updated two models individually to revision 2. Three placements, identities, PBR and collider overrides, scene binding, and prefab dependency survived. A missing mesh referenced by an unopened prefab was rejected and the previous GLB and catalog bytes were retained. The saved scene reopened and its independent Player rendered after the source was renamed. The editor command layer batches updates to existing colliders. Batch import presets and bulk material/collision/LOD authoring remain open. [Native test](../../apps/editor-e2e/production-reimport-qualification.test.mjs) · [Report](D:/GameEngineProjects/engine-milestone-04-20261206/refresh/prop-pack-74lU6N/prop-pack-report.json) |
| 05 | Partial | Streaming, terrain, foliage, shadows, texture filtering, particles, and distant geometry controls exist. The RTX 4070 recorded Editor/Player host gap p95 of 270.789/270.261 ms on the complete replay. About 98% of Player host gaps were 255–275 ms, and the same band persisted in the fresh 120-tick prefix despite a different median GPU duration. At the 481 ms Editor rear-wall gap, the queue call itself was 0.036 ms and the available GPU query was from the preceding submission. Set budgets on target hardware and measure host scheduling, render preparation, fence wait, and swapchain acquisition before choosing an optimization. [Castle measurements](castle-release-qualification.md#presentation-measurements) |
| 06 | Partial | The refreshed Windows x64 NSIS installer and Player built. Earlier native evidence covers older scene migration and recovery. The refreshed portable verifies independent export with the source renamed. The independent clean Windows installation test requires a second machine or a Vulkan-capable VM. The current account cannot access Hyper-V and Windows Sandbox is absent. [Windows release](castle-release-qualification.md#windows-candidate) |
| 07 | Partial | The scene stores a validated layer-aware navigation bake. Editor Scene Information accepts authored horizontal cells and door spans, and viewport options show portals. Shared Play queries use current gate collision. Tests cover sized agents, stair treads, closed-gate routes, unreachable goals, persistence, and live collision changes. Remaining work is geometry-derived baking, NPC motor and path following, and actual castle traversal. [Navigation](../../crates/engine-core/src/npc_navigation.rs) · [Runtime queries](../../crates/engine-core/src/simulation_session/navigation.rs) |
| 08 | Verified for the three rigid-body acceptance fixtures | Opt-in scene rigid bodies use Rapier through the shared fixed-step session. The project manifest binds bodies, initial velocities, friction, gravity, CCD and hinges. Positions update the scene and collision world together. Invalid authored geometry or rejected actions roll back. The crate, hinged door, and fast body each matched 108 committed ticks and ten exact position samples in Editor Play and the independent exported Player. The workflow uses manifest-level settings and explicitly registered solver surfaces. Inspector convenience and dense-body performance are separate follow-ups. [Scene bindings](../../crates/engine-core/src/rigid_body_scene.rs) · [Solver](../../crates/engine-core/src/dynamic_physics.rs) |
| 09 | Partial | Animation layers, graph controls, authored clips, foot IK and Timeline cues exist. Cross-rig retargeting, full pose diagnostics and an exported cinematic coordinating cameras, animation, audio and subtitles remain open. [Animation](../../crates/engine-core/src/animation) · [Sequence](../../crates/engine-core/src/sequence.rs) |
| 10 | Partial | Authored emitters, pools, particle collision, spatial audio, mixer buses and room response exist. Compound collision and rotated-roof fixtures extend particle coverage. Reusable multi-emitter effect curves and full-route stress acceptance remain open. [Particles](../../crates/engine-core/src/particles.rs) · [Audio mixer](../../crates/runtime/src/scene_audio/mixer.rs) |
| 11 | Partial | Game HUD, pause UI, action input, subtitles, and typed progress exist. Controller-first UI navigation, remapping and persistence, text scale, localization, and save migration need an end-to-end reference game. [Game UI](../../crates/runtime/src/game_ui.rs) · [Game progress](../../crates/engine-core/src/game_progress.rs) |
| 12 | Partial | Native modules and bounded project Rust/Wasm scripts provide gameplay extension paths. Importer and authoring plugin entry points, diagnostics coverage, and iteration timing need production verification or implementation. [Script runtime](../../crates/script-runtime) |
| 13 | Partial | The profile exporter turns a bounded Vulkan capture into timeline events with host gap and latest GPU timing, inventory bytes by allocation kind, and successful scene-load phases from the same process. It exported all 3,714 route gaps from both prior hosts. A fuller CPU and GPU pass breakdown is needed to attribute the rear wall hitch. [Exporter](../../scripts/export_frame_profile.py) · [Castle measurements](castle-release-qualification.md#presentation-measurements) |
| 14 | Partial | Compiler CLI compares validated scene and prefab data by stable entity ID and reports three-way overlapping edits, including edit versus deletion. It reports conflicts without modifying files. Clean reproducibility and incremental build evidence, automated release qualification, and validated conflict resolution remain open. [Authoring review](../../compiler/src/authoring_diff.rs) · [CLI tests](../../compiler/tests/cli.rs) |
| 15 | Missing | Current replay uses local input and shared simulation. Working client/server sessions, replication, and the latency/loss acceptance fixture still need implementation. |
| 16 | Partial | Windows x64 is the available native Editor and Player target. `wasm32-unknown-unknown` is used for scripts. Local Ubuntu WSL has a virtual GPU and Wayland socket, with no Cargo or Vulkan diagnostic on its path. Graphics, input, audio, and storage on additional target hardware remain unqualified. |
| 17 | Missing | Screen-space UI and orthographic 3D cameras exist. Tilemap and sprite authoring, dedicated 2D physics, and an exported playable 2D project remain missing. |

## Interfaces and verification

- `compiler --diff-scene before.json after.json` and `--diff-prefab` report entity, order, and document field changes. `--check-scene-conflicts base.json left.json right.json` and `--check-prefab-conflicts` report overlaps. Arrays within an entity are reviewed as one field. A clean overlap report still requires link validation during merge.
- `python -B scripts/export_frame_profile.py <vulkan-metrics.json> <new-output.json> --scene-load-log <session.jsonl>` exports a local trace. The optional date window uses UNIX milliseconds. Capture timing reflects host presentation and the latest available GPU duration. The correlated load phase timestamps are placed using the terminal log timestamp. GPU duration is not a timeline of Vulkan passes.
- The full locked offline Rust workspace test-source check passed. The collision source run passed 18 focused integration tests and 23 collision unit tests. Seven navigation and activation tests and eight native viewport controller tests passed. The navigation workspace save/reopen and Player staging test passed. Eleven focused solver and bound-scene physics tests passed, plus the Euler regression. Eight compiler CLI and three Python profiler tests passed.
- Physics native results and timings are in `D:/GameEngineProjects/engine-milestone-08-native-20261206/test-runs/final/rigid-body-5a7dkH/`. The tested Editor SHA-256 is `ee5fca443a7e3da5104efe7d2af08766a17aec99104a06f0087749d6d5e0030d` and Player is `728c3c000c6c37f6af697062a41865be3f3a580e4328c1eb9024e86381ad4745`. The existing installation has different hashes. The later portable refresh includes the Editor collision receipt fix and additional compound memory budgeting.
- The refreshed portable package is `D:/GameEngineProjects/engine-milestone-08-native-20261206/portable-refresh/Editor`. The Editor SHA-256 is `bf9c8fc55c4555004059f7ae745cf0a584d668c0d1fd2a5ae716114f21fbbe49`, Player is `205261630a2224f52333a1b1d0ceb2d8d3b2bd18d0c46178e4c931d09f067116`, and compiler CLI is `3d7fa4d13dae61f5a6ce75302dc73c0e4dc3535ac5f63f334b2653bfb66fb4fd`. [Build identity](D:/GameEngineProjects/engine-milestone-08-native-20261206/provenance/portable-refresh-identity.json)
- The unsigned installer in `D:/GameEngineProjects/engine-milestone-08-native-20261206/installer-refresh/` has SHA-256 `fb378a5923033d23bbd28c194ca73fdc9d83ec68f15cd42655761436fc5691d2`. Its Editor is `410aae78f5665d1d4bcdde67d620f4bda630ea32413240a259c89a5314c73e14` and its Player matches the refreshed portable. The installer build log is `target/production-milestones-headless-20261206/installer-refresh.log`.
- `target/production-milestones-headless-20261206/castle-route-from-original.json` records the full fresh CPU replay, starting with the original-scene archive and applying the route setup commands. The semantic castle scene diff in the same directory identified the player spawn move by stable entity and `/transform/position`.
- `target/pre-course-completion/native-1796553114060.json` records the refreshed native Castle controls. In the original-scene copy, the closed-gate trace matched 307 ticks and 26 positions and the Great Hall trace matched 910 ticks and 76 positions in Editor Play and the exported Player after the copy was renamed. The live Highlands scene and installed Editor SHA-256 still match the recorded baselines. The complete connected native replay, with its performance evidence, belongs to the prior instrumented candidate.
- The complete `python -B test_all.py` run passed on the current checkout with `CARGO_BUILD_JOBS=2`. It covered 1,933 Rust tests with 42 ignored, Rust documentation, 17 Dashboard tests, 1,069 Editor tests, and 165 Python tests. The first run was interrupted during compilation when its build load competed with native verification. The lower-concurrency rerun completed. Evidence is `target/production-milestones-headless-20261206/aggregate-limited.log`.

## First-pass next acceptance work

1. Qualify the new Windows build and fixtures, then run the castle route with the resulting package. Keep paired build hashes and measurements.
2. Agree the castle hardware and frame, load, and memory budgets. Profile below the present sample to isolate rear-wall stalls and close the collision and movement gaps.
3. Complete production NPC movement, model-pack reimport, an authored hinge workflow, and the remaining gameplay, tooling, and product-platform acceptance by milestone.

## Follow-up implementation

The second implementation pass continues at `50fca83c39357ecebfc17b7be5c31e6053e9fe73` on the local working tree. The new work keeps the live Castle and installed Windows Editor read-only. This section records the changes made since the counts and package identities above.

| ID | New behavior and evidence | Remaining |
| --- | --- | --- |
| 01 | The final portable Player re-ran the full Castle route from the previously exported raised-gate variant, with its source moved away. It matched the reference summary and all 310 position checks over 3,714 ticks. [Connected route report](../../target/pre-course-completion/pass2-visible-connected/player-route-report.json) | The complete current paired Editor and Player route uses two build identities. Re-run the paired Editor route on the new portable for same-build evidence. |
| 02 | Mesh-based convex hulls and static triangle colliders are baked from the selected glTF mesh in the Collider Inspector. The runtime uses shape sweeps and debug outlines with bounded geometry and queries. Five shared mesh, 15 particle, 18 legacy collision/movement, and 24 collision unit tests passed. The loader test baked both shapes from a local-space glTF tetrahedron. The final Windows portable baked a 36-triangle arch and an eight-vertex convex wall, saved, reopened, and exported them. The actor crossed the opening at tick 130 and stopped at the wall. Both hosts completed 207 ticks and matched all 18 actor samples after the disposable source was moved. [Mesh collision](../../crates/engine-core/src/collision/geometry/mesh.rs) · [Native report](D:/GameEngineProjects/engine-production-pass2-20261206/native/mesh-collision-author-OeKXRt/mesh-collider-report.json) | Static triangle meshes use a fixed 45° walkability limit. A steep seam grounding transition remains open. Castle still uses its existing collision setup. |
| 03 | The archived connected Castle trace has 3,713 consecutive camera and actor deltas at 60 Hz. Per-tick eye displacement was 0.0793 m p95 and peaked at 0.0945 m at the jump takeoff. Over the takeoff-to-settled window, the camera-to-actor vertical offset changed by at most 0.012 mm per tick. [Motion analysis](D:/GameEngineProjects/engine-production-pass2-20261206/archived-castle-camera-motion.json) | The archive covers fixed-step smoothing data. Native camera presentation, clipping and torch observation in both play modes stay open. |
| 04 | Multi-object Mesh Setup applies a base color and fits missing oriented-box colliders from selected mesh bounds in one edit. The native test passed multi-select, Undo/Redo, save, reopen, export, and independent Player smoke. It retained PBR, alpha, placement and mesh IDs, and the existing collider. Project Mesh Visibility now reviews and applies multiple LOD chains from a JSON batch. The latest portable rejected a duplicate base, applied two chains in one edit, preserved occluders, reverted both chains in one Undo, and exported the new catalog dependency. The exported Player started with the source renamed. [Mesh Setup report](D:/GameEngineProjects/engine-production-pass2-20261206/bulk-mesh-setup/mesh-setup-authoring-zUcRCc/bulk-mesh-setup-report.json) · [Bulk LOD report](D:/GameEngineProjects/engine-production-pass2-20261206/native-readiness-final/bulk-lod-chains-lPhjss/bulk-lod-report.json) | Implement pack-level batch import presets and verify the combined pack workflow. |
| 05 / 13 | `ENGINE_FRAME_PACING=1` now adds bounded CPU phase measurements and submission-associated GPU timestamps. The full visible Player replay on the RTX 4070 recorded 3,714 host gaps at 271.115 ms p95 and 304.953 ms maximum. Across the last 2,048 detailed frames the shared previous-frame wait measured 254.897 ms p95 and the GPU command interval measured 65.533 ms p95. First presentation took 15.331 s. Peak working set was 762,765,312 bytes and tracked peak Vulkan allocation was 466,851,440 bytes. The subsequent portable adds separate nonblocking readiness observations before the unchanged combined wait. A matched 120-tick Player prefix found both fences unsignaled 112 times, acquisition alone signaled six times, and both signaled twice. The two observations are sequential. [Profiler](../../crates/renderer/src/frame_profile.rs) · [Full route](../../target/pre-course-completion/pass2-visible-connected/frame-phase-summary.json) · [Fence capture](../../target/pre-course-completion/pass2-fence-120/frame-phase-summary.json) | Correlate the Editor rear-wall hitch with fence and display readiness. A pre-wait snapshot cannot tell which fence ultimately took longer. The external display capture returned no samples. Set target budgets and measure again after optimization. |
| 06 | Rebundled the validated portable Editor and Player as an unsigned Windows x64 NSIS candidate, preserving the tested portable Editor bytes. The optional Dashboard uses the cached prior release binary. The installer SHA-256 is `a8c9ce9b8f2d59d8fc0f7c12922a412779c8fe46d3c86462b361cf40a8741f60`. The final portable repeated legacy schema 7 migration, draft checkpoint after interruption, restoration, explicit schema 8 save, and Player startup after moving the temporary source. [Installer hashes](D:/GameEngineProjects/engine-production-pass2-20261206/installer-from-portable/input-and-installer-hashes.json) · [Recovery report](../../target/pre-course-completion/native-recovery-8YJn03/recovery-report.json) | Install and qualify on an independent clean Windows environment with Vulkan. The live installation is unchanged. |
| 07 | Authored followers now drive the existing character motor. Twelve focused Rust tests cover step traversal, live gate rerouting, unreachable goals, and arrival. A native Inspector test derived a box floor cell with 2.5 m clearance and persisted it after explicit bake and save. A separate native route with manually entered cells and a gate already closed took the bypass and stepped up, matching 244 ticks and all 21 samples in both hosts. The standalone headless fixture reached `[1.99997, 0.63001, 0.08193]` after 300 ticks. [Engine fixture](../../crates/engine-core/tests/navigation_follower_api.rs) · [Floor bake](D:/GameEngineProjects/engine-production-pass2-20261206/native/navigation-floor-bake-lFwKJ7/floor-bake-report.json) · [Follower route](D:/GameEngineProjects/engine-production-pass2-20261206/native/navigation-follower-ITT0de/navigation-report.json) | Mesh-wide walkability extraction, automatic obstacle clipping, avoidance, and Castle authoring remain open. |
| 09 | `compiler --retarget-animation` bakes an explicitly mapped clip onto a rig with revision-pinned source and target GLBs. A Knight attack produced seven channels on the Warden and matched 30 staged headless ticks. Separate checks retained clip IDs and verified five scaled hip translations. A native Timeline test passed authoring, save, reopen, Editor Play, and independent Player export. The Player's rendered frames showed the camera cut, motion from the second animation, exact subtitle, and restoration of the default camera and idle pose. Both hosts completed 21 WinMM buffers, with four Editor and five Player underruns during screenshot capture. The exported headless replay triggered the audio cue at tick 24. [Retarget report](../../target/retarget-qualification-4048b3fa/report.json) · [Timeline evidence](D:/GameEngineProjects/engine-production-pass2-20261206/cinematics-final/cinematic-oXhuNM/cinematic-report.json) | Native pose debugging remains open. The caption fixture validates presentation and audio submission with capture enabled. Clean audio pacing and waveform verification are outside this result. The dedicated Rust retarget test binaries were deferred due to space. |
| 10 | Particle Designer and fixed-step playback now support bounded size, color, and opacity keys. The renderer uses alpha blending and depth tests for curved particles. A native Player pixel check measured `[137, 224, 0]` for quarter-opacity red over green and `[255, 0, 0]` for the opaque control. [Emitter settings](../../crates/engine-core/src/components/particle_emitter.rs) · [Particle tests](../../crates/engine-core/tests/particles_api.rs) | Native Editor-to-export acceptance for authored curves and full-route rain and audio stress remain open. |
| 11 | The Player's persisted text-size setting now scales authored HUD and pause document glyphs within their layout rectangles. All eight focused runtime UI tests passed, including a glyph size check. Player preferences already accept schemas 1 through 6. The optional Cinder Oath Practice checkpoint restores a fresh arena from its project and arena identities. [UI runtime](../../crates/runtime/src/game_ui.rs) · [Player preferences](../../apps/game/src/player_controls/preferences.rs) · [Practice storage](../../apps/game/src/cinder_checkpoint/store.rs) | Localization, generic gameplay progress persistence and migration, and a full native accessibility reference game remain open. |
| 12 | The Create and Edit Rust Script dialogs now explicitly check an unsaved draft with the local Rust compiler and the production Wasm ABI validator. The latest packaged Editor reported a source-line error and accepted the corrected draft in 522 ms in one repeat, retaining identical project bytes and Edit revision. Both opt-in Rust script-package tests passed on prior aggregate binaries, covering EditorSession and staged Player execution and a projectile hit script. Read-only third-party access already exists through the packaged MCP authoring worker. [Native draft check](D:/GameEngineProjects/engine-production-pass2-20261206/native-readiness/script-draft-check-DXgD9F/script-draft-check-report.json) · [Script package tests](D:/GameEngineProjects/engine-production-pass2-20261206/archived-script-package-tests.log) | Project-authoring mutation and third-party importer APIs remain open. Script checks use the trusted-source compiler, which runs with the current process's filesystem access. |
| 14 | `compiler --merge-scene <base> <left> <right>` and `--merge-prefab` emit validated canonical JSON. They merge independent edits by stable entity identity, retain insertions and explicit order, and reject ambiguous overlaps. The source documents are read-only. All nine CLI tests passed before retargeting changes. The existing automated release qualification passed 15 script tests, including dirty-source rejection and independently copied package verification. [Merge implementation](../../compiler/src/authoring_diff/merge.rs) · [Release qualification](../../scripts/qualify_release.py) · [Test results](D:/GameEngineProjects/engine-production-pass2-20261206/release-qualification-tests.log) | Run the clean native release workflow, collect reproducibility and incremental build evidence, and run independent installer acceptance. |

The final portable package is at `D:/GameEngineProjects/engine-production-pass2-20261206/portable-final/Editor`. The Editor SHA-256 is `84d63f684af64122ee9a3108df69cb349898b49525c34885b95555fe76fdcbe1`, the Player is `a4f5563084194a8fc9e1e7379356b9c8b6daf81898bba061665dad975b5c3b96`, and the release compiler is `c625554d331f9c0e1d971a45a7b101d40f4ec8208e46d1378df5e098c87a7d3e`. The input manifests bracketing the portable build show a change in the retargeting unit-test import only. All 1,074 Angular Editor tests passed and the Angular production build passed. The complete offline locked Rust workspace test-source check passed. Native results cover collider authoring, follower replay, floor drafting, bulk mesh setup, the Timeline, and legacy recovery. The full executable Rust aggregate result above predates this pass. [Native collision and navigation log](D:/GameEngineProjects/engine-production-pass2-20261206/native-acceptance.log) · [Timeline test log](D:/GameEngineProjects/engine-production-pass2-20261206/timeline-final-test.log) · [Workspace test-source log](D:/GameEngineProjects/engine-production-pass2-20261206/workspace-final-check-2.log)

The live Castle scene and current installed Editor still match the earlier SHA-256 baselines. The new portable tests use local disposable projects. Independent installer and real additional-platform qualification remain open.

The subsequent portable is at `D:/GameEngineProjects/engine-production-pass2-20261206/portable-readiness/Editor`. Editor SHA-256 is `c088a6d9dbda912c34ba7a3ed23cc800d9ca6b10150900b9c8da90e91eaa6bcd` and Player is `5812d5d7640796feb05ce877ba21240fe949e0cd58be78f8a4d9135be58a8b1f`. Its production source manifest matched before the frontend build and after bundling. An initial build receipt comparison picked up the LOD template fixes and a test synchronization change made before the frontend compiled. A follow-up native test edit opened the Assets pane before checking drafts. The compiled sources are unchanged by that test edit. The full Rust workspace test-source check, Angular production build, 1,085 Angular tests, five Python profiler checks, and both new native tests passed. The matching unsigned NSIS installer SHA-256 is `794772fb5006c161cd8d2ce3281335f1e5d1c6cfab7b9c46513b7e20f8a541fc`. [Latest native tests](D:/GameEngineProjects/engine-production-pass2-20261206/native-readiness-final-tests.log) · [Latest workspace check](D:/GameEngineProjects/engine-production-pass2-20261206/readiness-workspace-check.log) · [Installer hashes](D:/GameEngineProjects/engine-production-pass2-20261206/installer-readiness/inputs-and-installer.json)

## December 6 commit block review

Reviewed the pending local work over `50fca83` on `main` across the Angular Editor, Tauri host, rendering,
engine and runtime crates, compiler, tooling, and maintained docs. Evidence from earlier production milestones
describes the builds identified in those entries. Absolute report links refer to local files on the test machine.

- Angular ignores retired Problems scans and stale orthographic picks. Navigation floor bakes retain the
  original selection through request and completion. Compact Hierarchy rows use the virtual list's fixed
  height so the selected row can stay fully visible beside creation feedback.
- Deferred Play errors match the original run, scene and attempt. Local shadow setup does not hold the
  workspace lock, and mesh and heightfield collider cooking share the existing bounded worker path.
- Compiler conflict reports agree with merge on incompatible insertions. Playtest source receipts reject a
  newly created asset catalog after preflight.
- Windows release packaging stages cross-drive resources on the checkout drive for Tauri and checks the
  packaged bytes against the original sources. The Quickstart uses the demo profile required by its exercise.
  The compiler, Player and authoring guides describe the current commands and controls.
- Desktop tests switch compact panels explicitly and use a visible target for mouse Back and Forward. The
  terrain traversal fixture requests Player focus before it waits for subsequent simulation ticks.

The locked offline Rust aggregate ran 175 test suites. It passed 1,961 tests and found one failing bulk mesh test
expectation. A color-only edit produces a delta. Adding colliders changes topology and produces a snapshot.
The corrected Editor workspace integration target passed all 181 tests, for 1,962 passing Rust tests across
the final target results, with 44 ignored. Rustdoc passed. The Editor passed 1,089 Angular tests and its
production bundle check. Dashboard passed 17 tests, Python passed 167, and the docs site generated and
link-checked 30 pages with eight passing tests.

The portable demo build completed with its output and Cargo target on a different drive from the checkout.
It verified all ten bundled guide hashes. Editor SHA-256 is
`001ca5fa0b78c8a1ab9b20fdf7e7f08bda736086acb431f83e9a61d9168131be`.
Player SHA-256 is `1381ef9a9d2a29b0e4336f79a44a9febf5cae34ec1a03c637edc6f99aace99d2`.

The broad portable pass verified 33 desktop cases, including Agent context, export, native transforms, Surface Snap,
Vulkan lighting and exposure, normal maps, and terrain sculpting. The final build passed all three compact
workflow checks, including full visibility of the created row, rename and parenting, Material Graph review, and
mouse Back and Forward. Windows denied foreground focus to the disposable Editor or Player in six cases. The
Scene popup, ruler, focus restoration, paired collider replays, and terrain traversal remain unverified in this
review. Workspace-wide Rust formatting reports 193 files, including 56 outside the pending block. The Git
whitespace check passed.

## Current next acceptance work

1. Verify the final candidate across the connected Castle route in both hosts, focusing on camera clipping, torch motion, the Great Hall landing, and the rear inner tower. Correlate the rear-wall sample with acquisition and submission fence readiness.
2. Finish the partial production workflows. Priorities are Castle-scale geometry navigation, visual pose diagnostics, reusable effects under route load, localization and save migration, and third-party authoring and importer extensions.
3. Run reproducibility and independent Windows installer checks. Build and qualify the missing multiplayer and 2D authoring subsystems, and qualify each additional supported platform on target hardware.

## Core 3D authoring parity

The December 12 scope uses Unity 6.0 as a reference for Windows 3D creation from scene authoring
through a standalone export. Each increment needs an Editor workflow and a check in the shared
runtime or exported Player where the authored data affects gameplay.

Scene Information now edits a selected object's rigid body through the existing undoable project
command. This adds body type, mass, gravity scale, friction, restitution, damping, and dynamic
continuous collision to the Editor. Initial velocities and existing hinges carry through edits.
The first slice is local on `main` over `390ebe6`.

All 170 focused Angular tests and 13 Rust physics tests passed. The production frontend built and
the [native workflow](../../apps/editor-e2e/rigid-body-authoring.test.mjs) authored a fixed floor and
dynamic crate, saved and reopened them, settled the crate in Play, restored the scene on Stop, and
started the exported standalone Player. The disposable debug Player needed the known Windows
smoke-test stack workaround (`-C link-arg=/STACK:8388608`).

Scene Information now also adds, edits, and removes a hinge between two authored rigid bodies.
The author sets local anchors, a shared axis, degree limits, and an optional motor. Matching
anchors uses the current body transforms. The [native hinge workflow](../../apps/editor-e2e/hinge-authoring.test.mjs)
saved and reopened a motorized door, verified rotation about the authored pivot in Play, and
started the exported standalone Player. Both native physics workflows, all 174 focused Angular
tests, and all 15 focused Rust physics tests passed. The changes are local on `main` over `390ebe6`.

Assets now reviews and imports a pack of static GLB models using one destination folder and
optional name prefix. Review lists each source and destination and blocks the whole pack if
any file fails. Apply requires the same workspace revision and unchanged input files, then
publishes the pack to the asset catalog in one transaction. The current standalone import
and reimport paths remain available.

The [Windows GLB pack workflow](../../apps/editor-e2e/glb-pack-authoring.test.mjs) rejected a pack
containing both valid and broken inputs without publishing files. It imported two valid models,
placed them in the scene, and verified their IDs after save, reopen, and Play. The exported
Player started after the source project and the external input folder were renamed. All 163
focused Angular tests and 55 focused Rust asset tests passed. The batch work is local on
`main` over `390ebe6`.

Assets can now create a Prop variant from a saved base asset. Variant files store a base asset
ID and sparse property overrides. The isolated Prop workspace can edit and revert names, local
transforms, and supported component values. Variants can inherit from other variants. Reopened
drafts inherit current base values, while placed links retain their reviewed source and can adopt
changes through the existing linked Prop update workflow. Export resolves variant assets for
the standalone Player. The [Windows variant test](../../apps/editor-e2e/prefab-variant.test.mjs)
created a variant in Assets, saved an override, changed the base, verified the combined result
after reopen and started the exported Player.

Scene Information can also derive draft navigation cells from selected box floors and active
solid, world-aligned box collision. It cuts out blockers and reduces headroom under overhangs
while retaining the gate and follower definitions for review. The
[Windows navigation replay](../../apps/editor-e2e/navigation-qualification.test.mjs) recorded a
follower detouring around a wall and reaching its goal. The exported Player replay matched after
the original source project was moved.

The GLB pack dialog now saves, updates, loads, and removes named presets through the project
manifest. Applying a saved preset sets the destination folder and name prefix for the pack.
Changing the preset invalidates the previous pack review. Save All preserves the named list.
The [Windows GLB pack workflow](../../apps/editor-e2e/glb-pack-authoring.test.mjs) reapplies saved
settings before import and checks the saved preset after reopen.

The combined production frontend built successfully. All three named native Windows cases
passed on the final package. Focused results also include 13 native Prop workspace tests,
37 runtime/compiler prefab and asset tests, 14 Rust navigation tests, 13 Rust preset/pack tests,
and the Angular variant, navigation, and saved-preset suites. The work remains local on
`main` over `390ebe6`.

| Workflow | Next acceptance |
| --- | --- |
| Physics authoring | Add Scene-view editing handles for hinge pivots and limits, then verify the edited geometry with a rotated pair in Play. [Unity Hinge Joint](https://docs.unity.com/en-us/engine/6000.0/manual/physics-section/physics-overview/joints-section/class-hinge-joint) |
| Asset imports and Inspector | Extend mixed-value editing to common component fields and qualify reimport beyond static GLBs. [Unity Presets](https://docs.unity.com/en-us/engine/6000.0/manual/assets-and-media/presets) |
| Props | Review all blocking inherited changes in deeper variant chains and qualify recovery across a shared linked-instance update. [Unity prefab variants](https://docs.unity.com/en-us/engine/6000.0/manual/working-with-gameobjects/prefabs/prefab-variants) |
| Navigation | Qualify sloped clearance and live gate routing over a Castle-scale route. [Unity AI Navigation](https://docs.unity3d.com/Packages/com.unity.ai.navigation@2.0/manual/index.html) |
| Multi-scene authoring | Extend explicitly loaded regions to additional active components and add authoring for reusable scene-qualified bindings. [Unity multi-scene editing](https://docs.unity.com/en-us/engine/6000.0/manual/working-with-scenes/multi-scene-editing) |
| Animation, effects, and game UI | Finish the existing pose diagnostics and reusable effects work, then verify an exported sequence with animation, audio, and subtitles. Exercise controller navigation, remapping, and versioned save migration in a playable build. |
| Packaging and diagnostics | Reproduce a clean Windows build and verify installation on separate hardware. Measure input-to-present latency and frame pacing in a small Scene and the Castle route, then attribute spikes to input handling, host work, or GPU work. |

### December 13 Core 3D follow-through

Prop variants record added children, removed inherited subtrees, and added, removed, or replaced
components against stable source IDs. The isolated Prop workspace identifies inherited and local
content and exposes restoration controls. The [Windows variant workflow](../../apps/editor-e2e/prefab-variant.test.mjs)
verified that the base file stayed byte-for-byte identical during variant edits and confirmed saved
overrides after reopen and standalone export.

Assets offers reviewed batch reimport for static GLBs. It matches native picker selections to their
recorded source paths, checks references and fingerprints, and uses the existing per-asset publication
path. The review must pass for every file. Publication stops at the first failure and reports completed,
failed, and skipped rows. A later failure leaves earlier successful updates in place.
The [Windows pack workflow](../../apps/editor-e2e/glb-pack-authoring.test.mjs) verified rejection of
a malformed replacement and then reimported two placed models with stable asset and mesh IDs.
The reopened scene and independent export used the replacement files.

Scene Information can derive walkable cells from selected horizontal rectangular Static Triangle
Mesh faces and flat Terrain Tile patches. Mesh rectangles require both triangles and the bake skips
slopes. Existing box blockers and higher selected surfaces reduce clearance. The shared character
motor now keeps contact at coplanar mesh-to-terrain seams. The [Windows navigation workflows](../../apps/editor-e2e/navigation-qualification.test.mjs)
verified a follower traversing both surfaces and a separate follower avoiding a box blocker. Both
recordings matched independent exported Player replays.

The Additive Scene View in Scene Information can display up to five registered scenes. Switching
the active edit target keeps unsaved drafts and separate scene histories. The composition is scoped
to the current Editor session. Scene selection, picking, lighting, and Play use the active scene.
The [Windows additive workflow](../../apps/editor-e2e/additive-scene-authoring.test.mjs) rendered
both scenes with identical entity keys, switched the edit target, verified that drafts caused no
file changes, and saved both edited scene files without changing the project manifest.
Shared scene references, cross-scene parenting, and runtime additive composition remain open.

The production frontend built. All five packaged Windows cases and 1,138 Angular tests passed.
The complete native host unit suite passed 218 tests with one ignored. The work remains local on
`main` over `390ebe6`.

### Core 3D recovery, uneven navigation, and additive Play

The Prop workspace opens a variant with a stale override in a recovery state. The author can
discard the affected edit or select a compatible inherited replacement. Repairs are undoable,
preserve independent overrides, and recheck the base before saving the variant. Newly authored
component overrides record their inherited provenance so a later base deletion can be reported.
[Windows recovery workflow](../../apps/editor-e2e/prefab-variant-recovery.test.mjs)

Collision-derived navigation supports planar polygon cells for irregular mesh triangles and
uneven heightfield triangles. The planner uses the plane height at the query point and along
shared portals, with step and clearance limits. Legacy rectangular cells remain supported.
[Windows navigation workflows](../../apps/editor-e2e/navigation-qualification.test.mjs)

The batch GLB reimport dialog can review and apply only failed and skipped files from a partial
run. A new review checks current sources and keeps earlier successes visible. The qualification
fixture used four distinct GLBs placed in a scene and referenced by a linked Prop. It induced a
partial failure and verified that retry advanced each model exactly once, preserving stable asset
and mesh IDs. The exported Player ran with both original source directories unavailable.
[Windows reimport workflow](../../apps/editor-e2e/glb-pack-authoring.test.mjs)

Additive Scene View can move the selected objects and their descendants to a reference scene,
preserving world transforms and recording a single undo across both drafts. Transfer checks
reject references whose target would change when ownership changes. Scene Information can bind
named gameplay actions to load and unload an authored world region during Play. The existing
streaming path enforces resident limits and defers retirement while gameplay occupants need the
region. Gameplay modules can resolve a live reference by scene ID and entity key. Native input
loaded and unloaded the region in Editor Play and in an independent export. The Player redraw
scheduler now keeps polling after a new request, including when an otherwise idle scene would sleep.
[Windows editing workflow](../../apps/editor-e2e/additive-scene-authoring.test.mjs) · [Windows runtime workflow](../../apps/editor-e2e/runtime-additive-scene.test.mjs)

The two native navigation recordings matched their standalone Player replays. The slope route
crossed an irregular mesh, crested a terrain patch, and reached the authored downhill goal.
Six packaged Windows workflows passed. The production frontend built and all 1,139 Angular
tests passed. The native Editor host passed 221 tests with one ignored. Player unit tests passed
109 with 11 ignored. Region and multi-scene integration suites passed 32 tests with one ignored.
The work is local on `main` over `390ebe6`.

### Editor motion and frame pacing

A disposable debug Editor build used the RTX 4070 on Windows with Vulkan validation and
resource inventory enabled. Both runs used the same Editor binary. Six physical W/S trials in
each scene timed the first sustained change in composited viewport pixels. The median observed
upper bound was 12.4 ms in a seven-cube scene and 120.0 ms in the 15,142-entity Castle scene.
The native present gap p95 was 17.3 ms across 212 small-scene intervals and 117.0 ms across 34
Castle intervals. The pixel sampling cadence was approximately 16.6 ms. These are composited
pixel observations rather than physical display scanout times.

Castle's first frame took 225.5 s, including 221.0 s between native GPU preparation starting
and scene installation. During Castle flight, median scene preparation was 27.6 ms and median
command recording was 24.3 ms. Queue-present calls were 69 µs at p95. Prioritize verifying the
scene preparation and command recording costs on an optimized build before changing input routing.

## Core 3D review and verification

On 2026-12-14, the review started from a clean local `main` at `0d3ffc1`. The follow-up changes
are in the working tree. Acceptance covers correct scene ownership during pending edits, multiple
regions per input, unchanged terrain routes, verified file reads and the developer guides.

- The [additive inspector](../../apps/editor/src/app/modules/editor/workspace/scene-actions/scene-additive-inspector.ts)
  keeps reads and edits with the current visit to a scene. A previous visit cannot clear a newer
  request or show a stale result.
- The [shared scheduler](../../crates/runtime/src/world_streaming.rs) checks borrowed session data
  without building the gameplay status. The Editor and Player keep polling after one unload or a
  failed load so the other requested regions can finish. The Player retains the retry prompt for
  a failed region when another succeeds.
- [GLB imports](../../crates/runtime/src/assets/project_assets.rs) recheck the chosen path and use a
  bounded, verified file handle. Mesh checks use the captured bytes. The Windows Jenkins job skips
  workspace cleanup scripts and reporting if checkout failed.
- [Navigation](../../crates/engine-core/src/npc_navigation.rs) skips distant footprint comparisons
  and redundant polygon calculations. The work limits and seam tolerance still apply.

### Navigation measurements

Five paired Release runs on Windows 10.0.26300 and an i7-13700K alternated baseline and changed
binaries. The 21 × 21 terrain samples alternate 0 and 0.25 m heights at 2 m spacing. All ten runs
matched the hash of the 800 cells, the debug geometry with 1,160 portals and both paths.
Each run warmed each operation three times and measured 21 builds or 201 queries. Values below
are medians of the five run medians in milliseconds.

| Operation | Before | After |
| --- | ---: | ---: |
| Extract collision surfaces | 7.461 | 1.259 |
| Bake navigation graph | 18.448 | 1.097 |
| Find a four-cell path | 0.526 | 0.012 |
| Find a 40-cell path | 1.321 | 0.440 |

These CPU results apply to the terrain fixture. Castle camera pacing still requires a separate
optimized Editor capture. All 27 focused Release navigation tests and five runs of the standard
608-entity CPU performance check passed.

### Checks and remaining work

- `python -B test_all.py` passed 2,024 Rust workspace tests, 1,142 Editor tests, 17 Dashboard tests
  and 167 Python tests. Rust documentation completed with zero runnable doctests. The standard run
  ignored 44 opt-in Rust tests. The production Angular build and bundle isolation checks passed.
- Twelve Windows desktop cases passed together on the disposable debug hosts with the production
  UI. The run covered additive editing, GLB pack recovery, structural Prop variants and repair,
  rigid bodies, hinges, navigation, Particle Designer and bundled Player export. The first attempt
  at the variant export timed out during process cleanup. The harness now waits up to ten seconds
  for process exit without holding a finished Node worker open.
- Two opt-in Windows Vulkan tests passed separately. The hidden Player used in-process W and S to
  load and unload two regions in a single session. The grid case visited 49 regions twice,
  presented 14 checkpoint frames and stayed within eight resident regions.
- The Windows foreground checks stopped two interactive cases before keyboard input. Repeat
  `runtime-additive-scene.test.mjs` and the **Native Scene flight** case in
  `native-viewport.test.mjs` on a foreground desktop with the
  [test package and fixture paths](../../docs/testing.md#core-3d-authoring-checks). Set
  `GAME_ENGINE_EDITOR_E2E_PHYSICAL_INPUT=1` and `GAME_ENGINE_EDITOR_E2E_ALLOW_FOCUS_WAIT=1`.
  Unit coverage passed for the initial camera step, held-key capture and Shift acceleration.
- The 18 updated Engine Developer guides are listed in the [site checkpoint](../../docs-site/docs-state.json).
  The site rebuilt and checked 30 pages. All eight site tests passed. The Windows Jenkins change
  received static checks. Running Jenkins and the Unix-only directory redirect test remains open.
- The first aggregate left 16 Dashboard fixtures outside the requested target. Those run-specific
  directories were removed. The Dashboard tests now own their temporary directories and honor an
  existing absolute Cargo target. The focused rerun passed 42 tests with one ignored and left no
  new Dashboard directories.
