# Authored formats v1

Updated 2026-12-16 by Codex. The original implementation started at `e24ab84` and is now on `main` and
`origin/main` at `01ee38f`. The review changes below are local to the working tree.

All 19 previously blocked desktop cases passed in the [latest foreground verification](#foreground-verification-on-2026-12-16).

## Scope

Use the latest project, scene, prefab, variant, clip, Input Actions and feedback audio structures as v1.
Older authored documents must fail without rewriting files. Keep IPC, replay, progress and catalog revisions
independent. Both retained projects must render, play, save, reopen and export with the installed build.

- `crates/engine-core`, `bridge` and `runtime` validate the stored component records and asset references.
  Editor projections and clipboard transfers stay separate from disk. Prefabs and variants are distinguished
  by structure. Timeline key identity is stable through edits.
- `apps/editor`, `apps/editor-host`, `apps/game`, `apps/headless`, `compiler` and `apps/editor-e2e` use
  the same baseline. The MSVC debug Player stack reservation also covers the two Vulkan smoke examples.
- Converted 10 tracked manifests, 19 scenes, 11 prefabs, 10 clips and one conditional map. Decoded the
  13 older scenes with the original reader before removing it. Updated nested pins, Animator digests, sizes
  and catalog revisions in dependency order. The version reset does not migrate previous progress.
- See [scene persistence](../../docs/scene-persistence.md), [project lifecycle](../../docs/project-lifecycle.md)
  and the [documentation checkpoint](../../docs-site/docs-state.json).

## Evidence

- `python -B test_all.py --native` passed all nine groups. Rust passed 2,186 tests with 45 opt-in tests
  excluded by default. Admin passed 17, Editor 1,229 and Python 168. Both Vulkan examples and generated
  native game validation passed. Eleven separate renderer, runtime and Windows audio checks passed.
- `cargo test -p engine-headless -p compiler --features native-examples --offline --locked` passed 149 tests.
  Staged all ten manifests, using the generated block asset for First Playable and the optional example
  registrations for projects that need them. Verified v1 component scenes in the staged output.
- `npm.cmd test --prefix docs-site` rebuilt 30 pages and passed eight checks. All ten help files matched
  the sources. The additional Editor registry and schematic checks passed. `git diff --check` passed.
- On disposable copies, each project presented a Vulkan scene and Game frame, advanced simulation, stopped
  without changing files, saved a camera rename and reopened in another Editor session. Both exported Players
  launched with the source directory moved offline. Crossroads retained 238 entities and rendered its river.
  Castle retained 15,142 entities. Its fire clip has 179 unique keys and seven Animator instances with valid pins.
- All five Castle helper scripts passed syntax checks. The three movement helpers passed 20 headless probes
  against the converted Castle copy. Composer and fire generation used synthetic inputs. The prior composer
  staging files are absent. Original artwork and archived snapshots were left alone.

## Deployment and remaining verification

Installed and integrity-checked. The standard package at `D:\Builds\Game Engine\Editor` and the two projects under
`D:\GameEngineProjects` were updated together. Changed five Castle files, two Crossroads files, five Highlands
Python helpers and eight package files. The verified rollback snapshot, including the list of old and new SHA-256
values, is at `D:\Builds\Game Engine Cleanup Archive\20261216-authored-v1`. Rechecked all 98 pairs after
installed testing. The previous user saves and controls were not opened for writing. New project hashes identify
new development progress.

- On the installed package, repeated both retained project workflows on fresh copies. Both offline Players
  passed. Timeline button save and reopen retained the key ID and markers. Animator rebind and Play passed.
  The packaged input and feedback test passed, including controller layout, mix overrides, WAV preview, export
  and non-destructive rejection of obsolete versions.
- Canonical compiler comparisons read all 19 scenes and 11 prefabs without writes. Regenerating The Hollow
  Maze matched all nine output files. All 37 edited or new desktop test modules passed syntax checks.
- Windows Core passed 45 of 49 cases together. Escape and native focus recovery passed on a separate retry.
  Scene context-menu creation, Surface Snap and the native Animation Ctrl+S case still require a successful
  foreground run. One Surface Snap attempt acquired focus but timed out on the snapped drag.
- The additional 39-case run passed 23, including camera editing, Blender reimport, Prop variants and source
  recovery, terrain editing, lighting, fog, navigation, script isolation, mesh visibility and rigid bodies.
  The other 16 encountered Windows foreground checks after fixing the ambiguous scene picker and Inspector
  timing. They cover animated streaming, architecture, biomes, collision, acoustics, environment, PBR, playtests,
  additive controls, rural settlement, terrain traversal, four-track Timeline, water and partitioned creation.
  The optional Greatwood load benchmark requires a separate fixture and was not measured.
- The workspace formatting check reports differences in 208 files, including 181 outside the diff. No broad
  formatting rewrite was applied.
- Removed and verified the task build directories, test copies, conversion tools and generated caches.
  The rollback archive is separate from the active projects and installed package.

The initial runs left native input verification pending. No Computer Use session or manual desktop operation was used.

## Follow-up review on 2026-12-16

Five reviews covered the v1 implementation, with the installed package and live projects left in place.

- **Documentation.** Corrected seven Engine Developer guides, including the difference between the Editor
  projection and the scene representation on disk. Updated the checkpoint. `npm.cmd test --prefix docs-site`
  rebuilt and link-checked 30 pages and passed all eight checks.
- **Tests.** `tests/test_authored_formats.py` now checks all 52 catalog entries, nested captures and
  component versions, and rebuilds The Hollow Maze in temporary storage. The desktop Timeline test now
  exercises the Save button independently of the existing native Ctrl+S case and verifies the reopened digest.
- **Performance.** The engine-core scene writer validates content once and enforces the byte limit while
  writing. The performance example now reads and writes the disk representation. Alternating release builds
  produced identical canonical bytes. Median in-memory encoding fell from 84.71 to 72.55 ms on Castle
  (18 samples per build) and 2.22 to 1.81 ms on Crossroads (72 per build). Loading and peak memory were
  similar. These figures exclude file I/O and rendering. The core performance budget passed.
- **Refactor.** The compiler and engine-core use one top-level field probe for loose prefabs. This avoids
  materializing nested JSON during discovery. The typed readers still reject duplicates, ambiguous shapes
  and invalid records. The discovery tests also check that failed preparation preserves the original files.
- **Editor practices.** Open, refresh and recovery now share snapshot validation in `editor-updates.ts`
  before the service publishes workspace state. Incremental updates keep one validation pass. A regression
  test checks that an incomplete v1 response preserves the previous workspace.

`python -B test_all.py --native` passed all nine groups. Rust passed 2,188 tests with 45 ignored by default,
Editor 1,230, Dashboard 17 and Python 169. Separate runs passed 11 Player cases, six renderer cases and four
runtime cases, including hidden Vulkan presentation, camera parity, streaming, asset reimport, prepared
geometry, particles, real executable startup and silent Windows audio output. The native runtime check
overlaps the integrated run. Scoped Clippy completed with 10 warnings in unchanged engine-core files.

The offline portable Windows build included all ten help files with matching SHA-256 hashes. The 13 selected
desktop cases passed under command-line automation. They covered conditional input and feedback, prefab
variants and recovery, Timeline and Animator, save conflicts, independent export, three World Builder
workflows and both retained projects. Disposable copies rendered Scene and Game frames, advanced Play,
stopped without changing authored files, saved a camera rename and reopened in another session. Castle
retained 15,142 entities and Crossroads 238. Both exports launched with their source copies offline.

The review changes remain uncommitted and were tested in a disposable build. The previous installation
remains active. All 98 pairs of deployment and rollback hashes still matched after testing. Removed and
verified the review builds, test projects, exports and generated Dashboard caches. At this point 19 foreground
cases remained open, including the separate native shortcut test.

## Clippy and Windows qualification on 2026-12-16

Working tree on `main` over `01ee38f`. The release build includes the preceding five reviews and the
following engine-core cleanup. Reproduced all 10 Clippy warnings, then fixed them without lint allowances.
Grouped scene and spawn owner arguments and passed camera step inputs together in simulation and preview.
Simplified the foliage bounds test, supply checks, Game Builder defaults, probe and watershed cancellation
intervals, and material defaults. Public schemas and asset revisions are unchanged.

- `cargo clippy --offline --locked -p engine-core -p compiler --lib --no-deps -- -D warnings` passed
  with incremental caching disabled. `cargo test --workspace --all-targets --locked --offline` passed
  2,188 tests with 45 opt-in tests ignored. Seven additional hidden-window Vulkan tests passed for
  cinematic routes, region residency, camera parity, controller movement, component lifetimes, animation
  and reimport. The offline Windows portable build passed and included all ten help files by hash.
- Selected the 19 outstanding tests across 16 modules with the Node test runner, serial execution,
  the standard package, fresh profiles and the session mutex. The first run reached the foreground check
  in all 19 cases. Windows did not grant focus to 13 Editor and six Player windows. All native input
  checks stayed enabled. The seven projects exported by these tests launched independently in Player
  smoke mode. Their source and export scene, component and camera hashes matched after 90 headless tick calls.
- Separately compared the saved fixture for each of the 19 cases with a compiler stage. All 19 sets of
  headless hashes matched. The Workshop fixture retains an unused scripted gate prefab, so its stage used
  the compiler's `native-examples` feature. Replays checked the Timeline camera cut, subtitle, audio cue
  and camera return, both authored arch and wall collider routes, and traversal of the terrain seam,
  bridge and blocking slope. Each of the 19 stages ran the new stock Player from an independent working
  directory and presented a Vulkan frame. These checks do not qualify the interactive gestures.
- Retried all 19 checks on fresh copies with normal GUI launch visibility. The second run also had
  zero skips, zero passes and 19 foreground failures, with the same Editor and Player breakdown.
  No focus experiments were kept from those attempts. No Computer Use was used.

| CLI tests under `apps/editor-e2e` | Cases selected for foreground verification | Final pass count |
| --- | --- | ---: |
| `native-viewport`, `workflow-animation` | Scene context menu, Surface Snap, native clip Ctrl+S | 3/3 |
| `animated-region-qualification`, `architectural-gate-qualification`, `living-environment-gate-qualification` | Both animated region scenarios, architectural gate, living environment | 4/4 |
| `collider-qualification`, `runtime-additive-scene`, `playtest-qualification` | Both arch and wall scenarios, additive controls, two-scene recording | 4/4 |
| `biome-authoring-qualification`, `environment-acoustics-qualification`, `pbr-material-qualification`, `terrain-authoring-qualification`, `timeline-qualification`, `water-authoring-qualification` | Player focus for biome, room audio, PBR, terrain traversal, four-track Timeline and water | 6/6 |
| `rural-settlement-qualification`, `world-creation-qualification` | Rural route, new partitioned project | 2/2 |

The new standard package is installed at `D:\Builds\Game Engine\Editor`. Its hashes supersede the Editor
entries in the earlier v1 deployment record. The archived files and their original checksums remain intact.

| Installed file | SHA-256 |
| --- | --- |
| `game-engine-editor.exe` | `06E5A5081F1BABE8CB66D157402F326E98762AD89C07E8DA2C22ECC5EAB3446C` |
| `release\player\game.exe` | `FD97E2CCFA6E3D6A9A500D453F66C9C5E14E1BC7AF22AD2277DFD8B0C1CE4399` |

All 13 separate installed checks passed. They exercised conditional input and feedback, prefab variants and
recovery, the Timeline Save button, Animator playback, two save-conflict cases, standalone export, three
World Builder workflows and both retained projects. The Castle and Crossroads copies presented Scene and
Game frames, advanced Play, stopped without changing authored files, saved a camera rename and reopened
with 15,142 and 238 entities respectively. Each exported Player started with its source copy offline.
Rechecked all 15 installed files against the tested package, all 83 live project and generator files against
the deployment record, and the earlier archive originals. The separate temporary pre-update package was
removed after checking the installation. The source edits are local and uncommitted.

## Foreground verification on 2026-12-16

Local harness changes on `main` over `01ee38f`. The installed standard package and live projects were left in
place. The first diagnostic run in this session passed 18 of 19 cases before the focus fix. The earlier
blanket denial did not recur, so its original Windows trigger remains unknown.

- `apps/editor-e2e/run-windows.ps1 -Suite Foreground` selects the 19 named cases above. Supply the installed
  `-PackageDirectory` and the absolute `-HeadlessExecutable` built with
  `cargo build --locked --offline -p engine-headless` for Timeline replay. Core and Release selections
  are unchanged in both profiles.
- `foreground-preflight.mjs` opens a disposable Editor and waits up to four minutes for a verified foreground
  window before timed work begins. `native-pointer.py` and `native_focus.py` check window ownership and
  visibility while waiting up to two seconds per normal handoff. Only activation requests are retried.
  Native gestures retain their target and keyboard checks. Persistent denial fails the run.
- The water case had paired a 637×786 transition frame with an expected size that disappeared as Play
  resized to 1030×783. The test now samples fresh Play frames and restarts the interval after a resize.
  It keeps the original 450 ms interval and every river, pond, bridge and bank pixel assertion.
- Python discovery passed 174 tests, including five simulated activation checks in `tests/test_native_focus.py`.
  They cover delayed permission beyond 30 seconds, wrong or invalidated windows, active capture or menus
  and existing foreground ownership.

The final serial run on the installed Editor and bundled Player passed all 19 in 350.19 seconds using
command-line automation without Computer Use. JUnit and JSON each matched all 19 expected names across
16 modules with no failures, duplicates, skips or missing cases. Editor Play frames 10 and 17 at 1030×783
were 453 ms apart. Exported Player frames 1 and 4 at 1600×900 were 466 ms apart. Both comparisons
found changes in all 169 river pixels and zero changes in each of the three static patches.

Confirmed all 15 package SHA-256 hashes were unchanged. Removed and verified the temporary headless build,
fixture projects, exports, captures, raw reports and caches. No foreground cases remain outstanding.
