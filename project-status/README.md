# Game Engine current state

The Windows Editor, native Player, compiler, and headless runner already share an authored project model and gameplay
registration. The Editor can build scenes and reusable Props, save and recover edits, and launch Play or export. The
current checkout adds Scene Flow and streaming, viewport inspection modes, startup and mouse-input improvements, and The
Hollow Maze sample. The Agent explains the current project and external MCP clients can inspect it with consent. Asset
generation and reviewed scene composition are the next capabilities. [Development roadmap](development-roadmap.md)

## Checkout and handoff

The [runtime materials roadmap](roadmaps/runtime-materials.md) and
[current handoff](tasks/runtime-materials.md) track project-controlled rendering effects.

The [Windows release handoff](tasks/windows-editor-release.md) records the installed Editor and Player,
the [Rusty Crate 0.2.1 Alpha prerelease](https://github.com/MishaYanov/GameEngine/releases/tag/v0.2.1-alpha)
and the outstanding desktop issues. The release tag points to `02798626`.

The [authored format baseline](tasks/authored-formats-v1.md) covers the current v1 project, scene and asset
formats, the installed Windows tools and the Castle and Crossroads project conversion.

The engine work for world authoring, environment rendering, and large worlds is tracked in the
[World design engine roadmap](roadmaps/world-design-engine.md) and [current handoff](tasks/world-design-engine.md).
The 17 production acceptance milestones are tracked in the [production engine handoff](tasks/engine-production-milestones.md).
See the [Game Builder handoff](tasks/game-builder.md) for the FPS workflow and the
[World Builder handoff](tasks/world-builder.md) for drawing with asset buckets and testing the forest workflow.
The [playable projects handoff](tasks/playable-projects.md) covers startup profiles, village generation,
MCP planning, automatic gameplay checks and Windows launcher updates.
The [Crossroads handoff](tasks/crossroads.md) tracks Expedition gameplay, settlements, simulation,
design tasks and the playable Windows release.

The [Core 3D review](tasks/engine-production-milestones.md#core-3d-review-and-verification)
records the 2026-12-14 follow-up to `0d3ffc1` on local `main`. It covers multi-region actions,
scene switching, GLB reimport, navigation timings and the current verification results.
See [Editor workflows](../docs/editor-workspace.md) for the authoring steps.

The 2026-11-30 cleanup started at `5c8b8c1` on `main`. It updated the repository layout and checked the affected
documentation and camera replay paths. [Cleanup handoff](tasks/repository-cleanup.md)

The capability inventory below records the 2026-11-25 inspection at `cc0e6b9`, including the index and working tree.
In that inventory, **at HEAD** refers to source at that revision and **local** refers to pending changes at the time.

Recent changes at HEAD include per-document Save All and draft recovery, native viewport overlay and input fencing,
stable Blender static GLB reimport, and revocable read-only external MCP. The project is qualified to different levels
by separate tests and native runs. A source entry point or a passing unit test covers the portion it
exercises. [Milestones 223–232 verification](verification/persistence-viewport-blender-mcp.md)

Installation stability has already been reviewed. Use the current Windows installation as the baseline for feature
verification. The Editor UI needs separate design work.

## Crates and compiler

| Package                | Ownership and current capability                                                                                                                                                                                                                                                                                                                                                                                                         | Gap or next check                                                                                                                                                                                                                       |
|------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `engine-core`          | Owns authored project and scene formats, typed edits, revision and undo, object behavior, input, fixed-step simulation, and typed progress. Local changes add attempt-scoped routes, Timeline cues and bindings, and prepared region updates. [Editor session](../crates/engine-core/src/editor/mod.rs) · [Game session](../crates/engine-core/src/game_session.rs) · [Timeline](../crates/engine-core/src/sequence.rs)                  | Verify cancel, retry, invalid arrivals and stale publication through both native hosts. Region changes rebuild some CPU world and collision state. Profile the target workload before optimizing it.                                    |
| `bridge`               | Re-exports the core editor command and journal contracts and supplies editor IPC and asset adapters. Local viewport actions add shading and selected vertices with typed validation and Rust defaults for older settings payloads. [Editor contract](../crates/bridge/src/editor.rs) · [Viewport contract](../crates/bridge/src/viewport.rs)                                                                                             | Cover Scene Flow through shared frontend and native fixtures. Confirm the supported policy for mixed frontend and native development builds.                                                                                            |
| `runtime`              | Resolves project assets, model and animation data, authored and native scenes, and presentation resources. Local changes extend the existing prefetch path and add prepared region streaming with an eight-region resident limit. [Asset manager](../crates/runtime/src/assets/asset_manager.rs) · [Scene synchronization](../crates/runtime/src/scene/synchronization.rs) · [World streaming](../crates/runtime/src/world_streaming.rs) | The Editor already retries failed scene transitions. Add an Editor retry for individual regions to match the Player and measure teardown during rapid replacement. Track logical asset bytes, renderer allocations, and process memory. |
| `renderer`             | Owns Vulkan presentation, meshes, materials, lighting, overlays, and resource retirement. Local Scene and Prop views use an optional depth-tested wireframe path and visible markers for selected vertices, with separate settings. [Window renderer](../crates/renderer/src/window_renderer.rs) · [Viewport handoff](tasks/viewport-shading.md)                                                                                         | Hidden smoke exercised static and skinned draw paths. Check visible desktop occlusion and dense-selection cost. Oversized topology can fall back to a filled surface, and repeated marker work is not currently capped per frame.       |
| `engine-logger`        | Shared diagnostics, correlation fields, memory snapshots, bounded disk records, separate error storage, and resource metrics. [Logger API](../crates/logger/src/lib.rs) · [Storage](../crates/logger/src/storage.rs)                                                                                                                                                                                                                     | Reuse correlation for scene loads, exports and future Blender jobs. Keep benchmarks tied to their fixture and respect bounded data retention. [Queue measurement](verification/logger-queue-measurement.md)                       |
| `cinder-oath-gameplay` | Shared Cinder Oath factory, opening route, duelist and Warden behavior, progress and restart. The bundled game is the established reference project. [Gameplay module](../examples/native-game-examples/cinder-oath-gameplay/src/lib.rs) · [Project](../projects/cinder-oath/README.md)                                                                                                                                                                         | Keep Cinder-specific rules in its module. Use a smaller portable key-and-door fixture for reusable Agent authoring acceptance.                                                                                                          |
| `gameplay-catalog`     | Common factory and object script registration for Editor, Player, compiler, and replay. Local registration adds The Hollow Maze alongside Cinder Oath. [Catalog](../crates/gameplay-catalog/src/lib.rs) · [Maze handoff](tasks/the-hollow-maze.md)                                                                                                                                                                                       | Verify the staged maze in Play and an independent export. Check game outcomes as well as asset identity.                                                                                                                                |
| `authoring-agent`      | Typed tool registry, scoped selection and asset context, a project help corpus, cited keyword retrieval, optional hybrid ranking, and a cancellable answer session. Local work moves the manifest near the crate with the same grants. [Bundle](../crates/authoring-agent/src/bundle.rs) · [Session](../crates/authoring-agent/src/session.rs)                                                                                           | The session returns answers and sources. Add structured proposals and validated adoption as distinct workflows. The existing read grant stays scoped to inspection.                                                                     |
| `compiler`             | Scaffolds a project, validates links and asset dependencies, stages a checked copy, and publishes it with a Player. Local preflight covers Scene Flow, Timeline and region references. [Preflight](../compiler/src/preflight.rs) · [Export](../compiler/src/export.rs)                                                                                                                                                                   | Qualify local sample and route fixtures from source through export and launch. Include rejected missing or changed dependencies and a copy that runs independently of its source.                                                       |

## Apps and integrations

| Area                                              | Current capability                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Gap or next check                                                                                                                                                                                                                                                    |
|---------------------------------------------------|--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| `apps/editor`                                     | Angular authoring workspace with Scene, Game, Props, assets, Inspector, graph tools, and contextual Agent. Also contains design previews and generators. Local changes add Scene Flow, viewport shading, Open Existing at startup, and mouse action mapping. [Editor workspace](../apps/editor/src/app/modules/editor/workspace/) · [Startup](../apps/editor/src/app/modules/project-setup/)                                                                                                                                                                                                           | Verify the visible authoring workflow on Windows. The Appearance theme picker is wired, and the older placeholder description in the developer guide needs reconciliation in a documentation update.                                                                 |
| `apps/editor-host` (`app`)                        | Tauri owns trusted window commands, the native viewport, project/save operations, previews, the Agent worker, and consent-gated MCP. Recovery retains one checkpoint up to 32 MiB at the original project location. Local paths coordinate region loading, pointer capture and viewport display. [IPC entry point](../apps/editor-host/src-tauri/src/lib.rs) · [Native viewport](../apps/editor-host/src-tauri/src/viewport/windows.rs) · [MCP scope](../apps/editor-host/src-tauri/src/mcp_access.rs) · [Recovery limits](verification/persistence-viewport-blender-mcp.md#verification-limits) | Verify pointer release, text input through an IME, Scene and Prop display isolation from Game, visible wireframes, and a real grant/revoke interaction. Large-workspace recovery latency remains unmeasured. Save Copy and cross-process locking are follow-up work. |
| `apps/game` (`game`)                              | Native Windows Player, input, camera and presentation, audio and gameplay integration. Local changes drive authored destination preparation, region residency and retry. [Player](../apps/game/src/main.rs) · [Scene transitions](../apps/game/src/scene_transitions.rs) · [Regions](../apps/game/src/world_regions.rs)                                                                                                                                                                                                                                                                                | Run the exported scene-flow fixture with visible input, audio, restart, and frame timing. Hidden captures do not establish how sustained play feels.                                                                                                                 |
| `apps/headless` (`engine-headless`)               | CPU-only project loading, bounded action and tick replay, and scoped camera, native state and scene hashes. Local replay drives pending authored route activation. [Replay](../apps/headless/src/replay.rs) · [Report](../apps/headless/src/report.rs)                                                                                                                                                                                                                                                                                                                                                 | Verify explicit route, Timeline and finish outcomes across source and staged copies. Hashes cover defined subsets of state and do not prove Vulkan presentation or audio output.                                                                                     |
| `apps/authoring-agent` (`authoring-agent-worker`) | Bundled worker provides local answers and optional loopback Ollama streaming. Its stdio MCP mode relays `editor.inspect` and `assets.query` under an expiring, revocable Editor lease. [Worker](../apps/authoring-agent/src/main.rs) · [MCP server](../apps/authoring-agent/src/mcp.rs)                                                                                                                                                                                                                                                                                                                | Exercise grant and revoke with a real MCP client and the packaged worker. Blender generation, structured authoring proposals and approved Editor writes are future work.                                                                                             |
| `apps/admin-dashboard` (`engine-admin`)           | Angular dashboard and optional Tauri desktop backend for bounded logs, metrics, trusted local build and test controls, boards, and an independent native project Builder. [Dashboard guide](../docs/apps/admin-dashboard/README.md) · [Desktop manifest](../apps/admin-dashboard/src-tauri/Cargo.toml)                                                                                                                                                                                                                                                                                                 | Verify desktop build controls, logs, and metrics when a change affects those workflows.                                                                                                                                                                              |
| `apps/editor-e2e` | Native Windows Editor suites cover authoring, packaged release profiles, viewport input, and world streaming. [Desktop test guide](../apps/editor-e2e/README.md) | Run the applicable suite with a portable Editor package and an isolated fixture directory. |
| Blender export add-on                             | Exports supported static meshes to GLB with persistent mesh IDs and descriptive provenance. The native importer consumes stable mesh IDs. The archived fixture exported in Blender 4.0.2 and 5.3.0 and passed native import/reimport. [Add-on](../integrations/blender/game_engine_export/blender_addon.py) · [Native mesh identity](../crates/runtime/src/assets/project_assets/mesh_source.rs)                                                                                                                                                                                                       | Inspect the imported fixture in the interactive viewport. Generation, Blender MCP, and verification of provenance at adoption are future work.                                                                                                                       |
| Developer site, launcher and release              | Root launcher dispatches the Editor, Dashboard, Player and checks. Jenkins runs workspace checks and frontends, with a separate Windows copied-Player job and host evidence verifier. The editor release script builds a portable package and an NSIS installer with a Dashboard option. [Launcher](../launcher.py) · [CI](../Jenkinsfile) · [Editor release](../apps/editor-host/build-windows-release.ps1)                                                                                                                                                                                           | Use the existing Windows Player qualification for new authored exports. Check packaging regressions when the shipped bundle changes.                                                                                                                                 |

## Current local work

The [directional shadows and project-owned export handoff](tasks/stable-shadows-and-project-export.md) records
the optional native export host, package integrity checks, fractional shadow filtering and the matched native GPU
and edge measurements on the 2026-12-19 checkout.

The scene-flow and maze handoffs record the originating checkout. Their owners and rollout order remain unconfirmed. Use
the matching source revision when taking either item into a cycle.

- **Character and gameplay authoring.** The local checkout adds Blender Character export, stable skinned reimport,
  one-leg runtime Foot IK, Rust script assets, and Inspector-configurable projectiles with PNG effects. The feature
  handoff records the staged-game and Windows
  evidence. [Character and script asset handoff](tasks/character-rigs-and-script-assets.md)
- **Scene Flow and world regions.** The local design and implementation cover routes, reusable Timeline data, region
  navigation, background preparation, and native transition ownership. The code crosses editor, core, runtime, Player,
  compiler and replay. [Design](../designs/scene-flow-and-streaming.md) · [Handoff](tasks/scene-flow-and-streaming.md)
- **The Hollow Maze and verified reuse.** The index contains the game module, project data, and ADR 0015. The sample
  records donor hashes and copies assets into the consuming project. The draft ADR defers persistent decoded-asset
  caching until a measurement justifies
  it. [Maze project](../projects/the-hollow-maze/README.md) · [ADR 0015](../docs/adr/0015-verified-asset-reuse.md)
- **Editor presentation.** Scene and Prop have separate Lit, Unlit, visible-edge Wireframe, and selected-vertex
  settings. [Viewport handoff](tasks/viewport-shading.md)
- **Project startup.** Open Existing now has a native picker and a guarded project open. Verify picker cancellation,
  stale requests, and focus restore in the desktop
  application. [Project setup](../apps/editor/src/app/modules/project-setup/project-setup.ts)
- **Mouse input.** Local input changes add mouse action mapping and owned capture. Verify save and reopen of mappings
  and release on Escape, focus loss and a project or view
  change. [Mouse mapping](../apps/editor/src/app/modules/editor/workspace/game-input/game-input-manager.ts) · [Input capture](../apps/editor-host/src-tauri/src/viewport_interaction/game_input.rs)
- **Coordination and documentation.** Agent profiles and the status workflow are local changes. Project status and cycle
  notes serve contributors. The developer site's checkpoint tracks its own inspection and publication
  workflow. [Agent index](../.agents/README.md) · [Contributor handoffs](tasks/) · [Site checkpoint](../docs-site/docs-state.json)

## Verification

`python -B test_all.py` passed on the inspected working tree on 2026-11-25. The run includes local Scene Flow, Timeline,
region navigation, viewport settings, and maze module tests. [Standard test runner](../test_all.py)

| Suite                       | Result                                                     |
|-----------------------------|------------------------------------------------------------|
| Rust workspace, all targets | 1,431 passed and 27 ignored                                |
| Rust documentation command  | Completed successfully and reported zero runnable doctests |
| Angular Editor              | 809 passed across 99 test files                            |
| Angular Dashboard           | 16 passed across 5 test files                              |
| Python tooling              | 159 passed                                                 |

The previous baseline at milestones 223–232 recorded 1,384 passing and 25 ignored Rust tests, green Angular and Python
coverage, a real Windows Vulkan presentation and DPI change, and Blender export/import evidence. The local viewport
implementation subsequently passed 23 focused Angular tests, 87 Rust tests, and an additional hidden Vulkan run with
static and skinned meshes. Remaining feature checks cover visible pointer and IME behavior, wireframe occlusion and Game
isolation, real MCP consent, and interactive rendering of the Blender
fixture. [Milestones verification](verification/persistence-viewport-blender-mcp.md) · [Viewport verification](tasks/viewport-shading.md)

The local hidden Windows Release measurements on an RTX 4070 showed Cinder Oath prefetch reducing preparation p95 from
4.326 to 2.841 ms, while first presentation p95 moved from 37.577 to 37.021 ms. Retaining disjoint Robot sources kept
about 104.4 MiB more in the settled source cache without a consistent presentation gain. The 49-region test peaked at
eight resident regions. Its update p95 was 0.514 ms while hidden checkpoint draws reached 250.708 ms. The separate CPU
precision probe passed its sampled checks through 100,000 world units. These results establish fixture-specific
evidence. Use visible Release runs to set frame and memory
targets. [Timing and streaming evidence](../docs/performance-baseline.md#scene-switch-and-streaming-measurements)

Begin the next cycle from a shared revision that includes the selected changes, with the fixture and acceptance scope
recorded. See the [development roadmap](development-roadmap.md), [coordination rules](../.agents/rules/coordination.md),
and [test commands](../docs/testing.md).
