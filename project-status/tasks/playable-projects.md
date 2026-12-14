# Playable projects and release workflow

Local changes on `main` based on `543daf4`, 2026-12-14. The goal is to take a blank project through
a reviewed game and world setup, gameplay checks and standalone export. This work extends the
[Game Builder](game-builder.md) and [World Builder](world-builder.md) handoffs.

## Try it

- **New Project → Blank** can open a first-person, third-person adventure, survival, platformer or
  top-down setup. Select a profile, review changes, apply and play. Leaving the profile blank opens
  the ordinary workspace.
- To start with terrain, open **Agent → Project plan**, select **Survival** and **Crossroads village**,
  then open World Builder. Turn on Live, inspect the preview, and use **Review → Apply Changes**.
  Return to **Scene → Agent → Project plan** to review the missing player and supply modules.
- **Check after each builder edit** runs gameplay on a copy of the active scene. It is opt-in per
  workspace. Use Replay for custom paths. Save and export from the ordinary project menu.

## Implementation and limits

- P0 covers the startup handoff, bounded search ranking, coalesced setup validation and the WebView
  frame interval history in the performance panel. Native viewport timing is tracked separately.
- P1 adds live draft previews, layer rerolls, terrain smoothing across tiles, bucket thumbnails and
  searchable modules under `apps/editor/src/app/modules/editor/workspace`. Live updates run after
  edits settle. Full 3D preview and scene changes remain explicit.
- P2 covers enterable rectangular buildings, a village with eight houses, straight streets with
  sidewalks and bridges between level banks up to 24 m apart. Patrols use two endpoints and a
  distance check that can see through walls. Movement animation requires a character with named clips.
  The engine code is under `crates/engine-core/src/editor` and `simulation_session/navigation`.
- The desktop and MCP share `apps/editor-host/src-tauri/src/editor/project_plan.rs`. An agent can call
  `project.plan` with a profile, starter and optionally a shared document ID and hash. Eligible checklist
  links across the whole document contribute to the plan. Tasks with unmet prerequisites stay blocked.
  Preview and propose the result with the existing builder tools. The desktop owns approval and
  gameplay execution. `project.checks` reads current evidence only.
- P3 adds a bounded forward and jump simulation using the project's keyboard bindings. It checks
  grounded spawn, movement, camera, restart and applicable builder interactions. It does not solve
  arbitrary maps or exercise gamepad-only routes. Results expire on revision, scene or asset changes.
- `apps/editor-host/build-windows-release.ps1` and `updates/` build a launcher and optional signed
  feed. Use `-AutoVersion` or a monotonically increasing `-ReleaseVersion`. Channel builds require
  `-UpdateChannel` and `-UpdateCertificateThumbprint`. The feed supports changed files, optional
  blueprint and asset downloads and rollback. The installer launcher verifies resources and checks
  that the Editor exists, since Tauri changes the Editor during bundling. The portable launcher
  and signed updates also verify the exact Editor hash. Publishing and Authenticode are separate.

## Verification on Windows

- Angular ran 1,191 tests across 143 files. The engine, compiler, bridge and runtime library suites
  ran 533 active tests. Seventeen engine integration suites covered 127 further tests and the authoring
  agent and worker ran 28 tests. A prefetch test now retries a contended nonblocking read within
  its existing deadline. The owner thread still uses nonblocking polling.
- `apps/editor-host/updates/tests/check.ps1` passed 32 signed update assertions, version validation and
  launcher integrity checks with temporary keys and a local feed.
- `apps/editor-e2e/project-plan.test.mjs` adds required desktop workflows for the top-down startup
  and the survival village. The second checks that review and simulation leave the document intact,
  then starts an exported Player with the source project moved offline.
- The editor host passed 253 active library tests with the packaged stdio worker. The typed input
  regression verifies that gameplay checks use a remapped jump action. The Rust totals exclude
  opt-in benchmarks and other ignored cases.
- A temporary standard x64 `-AutoVersion` NSIS build (0.1.197) passed archive integrity checks and
  `game-engine-launcher.exe --verify` in both portable and extracted layouts. The extracted package
  passed all six cases in `project-plan`, `game-builder`, `world-builder` and `release-profile`.
  In one forest run 578 instances took 167 ms to preview and 297 ms to apply, with a 95th percentile
  WebView frame interval of 18.1 ms. These are local observations, not a performance guarantee.

The changes are local and uncommitted. No installer was deployed, no release was published, and no
production certificate or remote channel was used. The previous builders installer remains unchanged.
Before distribution, build a fresh version from the intended release commit, then verify installation,
upgrade, rollback and uninstall on a clean Windows profile using the selected certificate and feed.

## Five-agent review on 2026-12-14

The tests, documentation, security, Rust refactoring and Angular best-practices reviews covered the
local changes above on the same base. The following follow-up changes are also uncommitted.

- MCP approval now belongs to the workspace. Opening Game Builder or World Builder to review a
  proposal no longer destroys the grant. The toolbar can revoke access. Play, returning to the
  Scene Inspector, a workspace change, or expiry end access. Late consent is discarded.
- The planner now offsets a new map once, using local coordinates for spawn and modules. Existing
  terrain uses world coordinates. Switching builders preserves optional profile modules and their
  relative placement. Closed previews and stale responses no longer switch tools or take focus.
- Camera changes preserve player heading. A custom body suppresses the generated avatar. Interaction
  layer selection, NPC arrival checks and terrain weight rounding use shared implementations.
- The updater checks for linked paths before opening local files and checks the requested signing
  certificate on the portable Editor. Local test releases passed 36 update assertions, five version
  checks and three launcher checks. Production certificates and HTTPS distribution remain untested.
- Six Engine Developer guides and the documentation checkpoint were updated. The site build checked
  30 pages and all eight tests passed. The ten packaged help sources stay within their size limits.
- The village desktop test now checks that Undo restores the blank scene, Redo restores the village,
  and applying player setup preserves the generated entities.

Final verification with `python -B test_all.py` passed all five suites. The runner reported 2,123
Rust and Rustdoc passes with 44 ignored, 1,199 Editor and 17 Dashboard tests, and 167 Python tests.
The workspace tests cover revocation from the toolbar in World Builder, Play and the Scene Inspector.
The packaged worker run passed 255 host tests with one ignored. These overlap the workspace suite.
The temporary standard x64 build passed archive checks, both launcher verifications and all six
desktop cases against the extracted files. All ten bundled guides matched their sources in both
packages. No live project or installed application was changed.
