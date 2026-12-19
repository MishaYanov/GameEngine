# Stable directional shadows and project-owned export

19 December 2026 · local `main` at `d1c50145` · Engine implementation and qualification

## Directional shadows

The renderer now uses nine fractional-texel quadratic PCF comparisons, the existing receiver-plane correction,
bias and border fade, and a 1024² near depth map. The near projection covers a 15 m camera-centered receiver sphere
with a 12–15 m overlap. Its fixed extent and snapped light-space center survive camera turns. Runtime render visibility
sets independent near/far caster masks. The atmospheric integration continues to use the far map. Directional draw and
triangle counts now include both passes. The near allocation and draw count are exposed separately. The standard
2048² far map falls back to its filtered single-map path if the near allocation is unavailable, or when
`ENGINE_DIRECTIONAL_SHADOW_CASCADES=0` is set.

Changes are in `crates/renderer` and `crates/runtime/src/scene/render.rs`. The neutral native workload in
`apps/game/tests/directional_shadow_native.rs` draws thin rails, a slope, masked vegetation, a skinned moving caster,
wet material and far casters. It measures 20 warm and 120 measured frames per arm at 1920 × 1080, exercises light
disable/re-enable, resize to 960 × 540, a changed render list and release of scene resources. It uses synthetic geometry
and does not load a real game project.

### Native measurements

Hidden optimized Release renderer builds on a GeForce RTX 4070, driver 610.88. The baseline renderer was extracted
from `d1c50145`. Device timestamp and wall-clock results were measured separately. Screenshot captures ran in separate
processes with the Vulkan SDK layer and are excluded from the timing figures.

| Final matched trial | Baseline | Near/far | Filtered far only |
|---|---:|---:|---:|
| Static GPU p95 (ms) | 0.277 | 0.394 | 0.160 |
| Moving GPU p95 (ms) | 0.449 | 1.848 | 0.379 |
| Static frame wall p95 (ms) | 16.927 | 17.014 | 17.274 |
| Moving frame wall p95 (ms) | 17.231 | 17.644 | 17.279 |
| Tracked GPU bytes | 17,774,736 | 19,871,952 | 17,774,800 |
| Color draws / triangles | 4 / 106 | 4 / 106 | 4 / 106 |
| Directional draw calls | 3 | 6 | 3 |
| Directional triangles | — | 208 | 104 |

The near map itself is D16 and allocates 2,097,152 bytes. Total tracked growth is 2,097,216 bytes, with zero steady
frame allocation growth. The direct renderer fixture submits all its caster geometry into both maps. Runtime
per-map culling was verified separately. The static GPU p95 increment is 0.117 ms, reaching the 1 ms target for
this arm. The moving increment is 1.399 ms and exceeds it. Trials conducted during concurrent compilation also
varied, so the moving target is still open. Wall time includes acquisition, CPU recording, submission and present
waits. GPU timing uses the prior completed device submission. A separate `ENGINE_FRAME_PACING=1` instrumented
trial separated these phases. Static/moving shadow-and-setup GPU p95 was 0.023/0.044 ms baseline and 0.052/0.060 ms
with both maps. CPU command recording p95 was 0.173/0.134 ms baseline and 0.173/0.136 ms current. Fence-wait p95
was 17.048/17.915 ms baseline and 17.149/31.285 ms current, with a moving outlier of 77.947 ms. The median fence
wait was approximately 16.4 ms for all arms. Color/post GPU timing and fence wait account for most of the measured
variation in that separately instrumented run, which had overlapping background build activity.

Near-edge staircase metric uses the visible right edge of the slope's cast shadow. At 125 rows (y 440–564) the
rightmost luma-132 crossing is interpolated between pixels, then its RMS horizontal residual from a fitted straight
line is calculated. Static frame 20, x 915–989, gives 2.7232 px baseline, 0.5634 px near/far and 1.6356 px filtered
far. Moving frames 160, 161 and 200 give 78.9%, 79.4% and 80.2% lower residuals respectively. Their x search
windows are 900–979, 900–979 and 870–979. The final shader repeated the exact pixel results. This is a local edge
measurement, with visible thin railing and foliage improvement in the captured frames. It does not establish a
general scene-wide temporal error bound.

- 117 renderer tests passed in optimized Release with Vulkan validation and debug assertions enabled. The separate
  native filtered fallback test and runtime near-only caster/LOD/occlusion test passed.
- Direct renderer Release fixtures passed on baseline, current and fallback, including the resize, disabled light,
  masked/skinned surfaces, steady allocation and scene resource release checks.
- Fresh engine-only portable Release built successfully, including the production Angular frontend and updated
  Player. The native lighting/exposure test passed Editor Play and source-offline standalone parity, including
  local shadows, probes and exposure. Launcher integrity and bulk LOD authoring/export also passed. The mesh visibility parity case
  produced byte-identical reference/optimized frames in each host. Its legacy single-map draw-count equality
  assertion was updated because independent map batching now records four reference draws and six optimized
  draws. The revised native test passed, with zero changed pixels across 1,086,090 Editor and 1,440,000 Player
  pixels. The additional PBR qualification reached the independent Player but could not acquire foreground.
  The living-environment qualification entered native Editor Play with volumetric dispatch but could not send
  movement because the test window lacked foreground ownership. Those full interactive routes remain open.

## Project-owned exports

The optional `project.json` `export` object accepts a prebuilt executable relative to the project and explicit
additional runtime files relative to the source and package roots. Omission selects the stock Player. Example:

```json
{
  "export": {
    "host": "bin/native-host.exe",
    "runtime_files": [
      {"source": "configuration/defaults.json", "destination": "runtime/defaults.json"}
    ]
  }
}
```

The project owns the native host build. Rebuild it against the intended engine checkout to obtain renderer changes,
then place the new executable at its configured relative path and export again. The host must accept `--player`,
start from the package working directory, load the adjacent `project.json` and `assets`, and use declared runtime
destinations. Keep save identifiers stable across ordinary exports. Fresh Playtest redirects the conventional profile
environment variables to a temporary directory and deletes it when the child terminates. The custom host must resolve
its saves through those variables to get this isolation. Existing engine manifest gameplay registry validation still
applies. Custom native-only logic can live in the host with no custom manifest module identifier. The export setting
does not invoke arbitrary build commands from a project.

Editor Project → Game Export Settings, then Apply and Save All, configures the host and extra files. Export Game
freezes that input set. Run Exported Game validates and runs the completed export. Rebuilding source inputs requires
a new export. A previously completed export remains a separate frozen package. The same compiler paths power the CLI:

```powershell
compiler --export <project.json> <destination-folder>
compiler --verify-export <completed-package-folder>
compiler --run-export <completed-package-folder>
compiler --run-export <completed-package-folder> --fresh-profile
```

The compiler checks portable paths, file and ancestor collisions, regular files, links and Windows reparse points,
platform executable format and architecture, source changes between preflight and staging, and exact staged file
fingerprints. The completed package includes `export-receipt.json` for integrity verification after relocation. The
receipt is an integrity record, without authenticity guarantees. Native semantic compatibility, required library
dependencies, and save behavior remain responsibilities of the project host.
Store ordinary mutable save and configuration output in the profile. The completed package remains a verified input
set. Additional files under `assets` must also leave the engine's packaged dependency graph valid, including its
catalog and prefab document conventions.

- Editor focused Angular suites passed 217 tests. Native command suite passed seven tests with one existing ignored
  Release Player build test. The new real desktop custom-export test passed on the fresh portable Editor with
  both native input pickers, Save All, Export Game, two ordinary runs preserving the test save, fresh profile
  cleanup, relocation and tampered-package refusal. The local Windows PowerShell registry authorization failure
  in the picker harness was resolved by using the available PowerShell 7 executable for the retry.
- Compiler library and generic native package integration passed 66 + 3 tests. The real Rust fixture host ran from
  a relocated package, checked the argument, working directory and runtime file, then passed fresh-profile creation
  and cleanup. The tests also exercised the stock completion path, executable format rejection, collision/link
  rejection, tamper checks and source-to-package identity.
- All nine tests in the existing `playtest_identity`, `project_gameplay_package` and `rust_script_package` compiler
  integration targets passed, including a separate run of the five opt-in Wasm compilation cases.

The initial implementation task's build, package, profile, log and screenshot workspaces were removed and their
absence verified. On follow-up the owner requested a scoped commit and push, installation of the verified latest
engine at `D:\Builds\Game Engine\Editor`, and cleanup of other local engine copies and engine-only archives.
Game projects, their archived source data, and save profiles are protected from this cleanup.

The rebuilt engine-only portable 0.2.1 package installed at `D:\Builds\Game Engine\Editor`. All 18 files matched
the package by size and SHA-256, and the launcher passed integrity before and after replacement and cleanup.
Installed Editor SHA-256 is `AFC14F2B0A406279A10870C59F28921012535ABA1B94449C49980CFEF9989131` and Player is
`5C624FF1432F57E3EF68B8FEDF8DB46BE6564E9B7AAC80111E7E20671FAF171C`. The installed Player presented a native
smoke frame in the neutral mesh visibility fixture and exited successfully. The package was built from the current
working tree, which also contains pre-existing edits outside this milestone's commit.

The registered `D:\Builds\editor\Game Engine` installation was uninstalled. The Valley preview, archived engine
installers and portable copies, engine-only milestone and cleanup archives, and the old repository debug and package
outputs were removed. A recursive inventory of `D:\Builds` found exactly one `game-engine-editor.exe`, in the
retained installation. Archived game projects, artwork, and Crossroads game/project downloads were retained in the
mixed archive folders. All 7,101 inventoried protected project, archive and profile files, totaling 14,066,974,666
bytes, matched on path, size, modification time and SHA-256. Temporary rebuild, smoke and preservation-audit
directories were removed and verified absent.
