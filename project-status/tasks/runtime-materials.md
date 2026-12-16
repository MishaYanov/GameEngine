# Runtime materials and visual effects

Started 2026-12-16 on local main at 7cf6bd5. The primary agent coordinates the
[ten milestones](../roadmaps/runtime-materials.md) and independent acceptance checks.

## M01 · Verified locally

Two static mesh renderers share an imported glTF material. A local action in a sensor animates
only the selected target from grayscale to color in two seconds. Keep Play state separate from
authored data, retain batching, and verify native parity with an independent export.

Changes span engine-core validation and simulation, runtime scene synchronization, the Vulkan
instance stream, desktop hosts, Angular component and machine editors, compiler and replay tests,
and eight Engine Developer guides. The fixture uses colored patches on one shared mesh and a
stationary grayscale control. It adds no example game or project-owned rules to the engine.

- The baseline core library passed 226 tests with two opt-in tests ignored. After input validation,
  327 focused checks passed and four opt-in tests were ignored. Controls Graph outputs and
  conditional layouts are checked against their reachable button bindings.
- The verification agent ran 75 focused tests, negative project checks and source/staged replay.
  The compiler and headless runner both reject the subsequently fixed unbound-action case.
- The renderer passed 104 tests including native checks. The primary agent reran Vulkan
  saturation and layout tests, the production bundle guard, and eight replay positions plus restart.
- On Windows x64 Release, with 1,000 changing values and one retained snapshot, median p95 CPU
  publication time fell from 93.8 to 5.1 microseconds across five paired trials. This excludes GPU time.
- The aggregate test_all.py --native run passed eight suites, including native scene rendering
  and save/reload. Generated-game validation requires a destination outside the repository.
  Its isolated rerun passed. The final button validation was covered by focused reruns.
- The standard portable Windows build from the milestone index passed the PBR and runtime material
  desktop suites. The primary agent verified native Play, held and resumed colors, Stop, staged replay,
  source-offline exported Player and restart. Screenshot capture waits for queued presentations.
  No installation was changed. Independent concurrent workspace edits were excluded.
- Static site rebuilt with 30 pages, eight checks passed, and the approved help corpus passed.

## M02 · Gate A

M01 landed in b3c0b9d. Reusable material files now use UUID catalog entries, bounded typed
defaults and sparse instance overrides. Mesh Renderer editing, shared definition publication,
Timeline and object-script saturation, probe baking, scene preparation and staging use those
bindings. Only base_color and saturation are rendered by the standard surface at this point.

- Isolated workspace tests passed 2,222 cases including Rustdoc. Focused Angular checks passed
  221 cases and strict compilation. Eight static site checks and five corpus tests passed.
- Verification covered two scenes, separate typed texture overrides, recataloging, cue and
  Wasm control, source-offline staged replay, and 15 invalid exports. A spawn-only definition
  gap found in review was fixed before commit. All 22 gameplay event tests then passed.
- The portable desktop exercises passed for Inspector creation, override, reset, Undo, Redo,
  save and reopen, and source-offline independent Player playback. The default path now uses
  the asset root because publication requires an existing parent. The final package passed the
  Inspector rerun. The final export reruns lost foreground focus, so the successful standalone
  pixel comparison predates the lookup optimization and spawn-only fix.
- In three paired optimized runs the median p95 for 1,000 scalar lookups dropped from 156.9
  to 41.3 microseconds with two parameters, and 3,798.3 to 460.4 with 64 parameters. This
  measures validated lookup alone. The optimized path borrows values without copying the map.

## M03 · Verified locally

M02 landed in 94978861. A fixed-step accumulator drives water, weather, precipitation and
opted-in single clips and emitters. Scale is an integer from 0 through 1,000 thousandths.
Machines and Timelines set it for subsequent steps. The current step and unrelated gameplay
keep their timing. A failed batch rolls back the clock. Shared environment profiles carry it
across scenes. Held poses and water avoid redundant redraws.

- 335 core and 110 bridge/compiler cases passed. The verification agent confirmed 53 targeted
  Rust checks and source/staged replay. The isolated Angular suite passed 217 tests.
- The packaged Editor and source-offline Player both showed gameplay particles and a material
  transition while the environmental emitter held, followed by resumption. The Player initially
  launched paused on lost focus. The successful run used bounded focus retries and longer key
  timing, incorporated in the harness while preserving process and foreground checks.
- The documentation build covered 30 pages, eight site tests and five help corpus tests.

## M04 · Verified locally

Scene Information edits a validated scene HDR profile, with Undo and a neutral default.
The existing present pass applies bounded bloom before tone mapping, then color grading
and vignette before UI. It needs no new render target or extra draw.

- 107 renderer tests including Vulkan, SPIR-V validation, 18 core checks, strict Angular
  compilation, 74 focused Angular cases and the production frontend passed.
- The help content changed during the first package build. The combined M04/M05 package
  passed the native gate after correcting menu selection and waiting for a fresh Play frame.
  Packaged Play and the exported Player with source offline produced grayscale patch
  readings 109, 139 and 75 in both hosts.
- The documentation site passed 30 pages, eight tests and five corpus checks.

## M05 · Gate B

The HDR grade now accepts per-instance saturation masks and up to eight weighted spheres.
Positions follow the owner transform, even outside the camera. Strongest contribution wins.
The renderer reuses HDR alpha, adds four instance bytes and 256 uniform bytes, and needs
no additional draw. Transparent surfaces do not write mask coverage.

- 108 renderer checks including Vulkan, all 23 SPIR-V modules, 12 authoring cases,
  11 core checks and six compiler cases passed.
- The packaged Editor and exported Player matched with source offline. The left plate
  retained color, only the middle of the adjacent plate retained color, and the third
  remained gray. The combined case also passed with environmental time stopped.
- 30 documentation pages, eight site tests and five help corpus checks passed.

## M06 · Verified locally

Texture contribution, normal strength, emission intensity, dissolve and transparency
animate independently. Dissolve uses matching camera and shadow UV coverage. The
source-over path orders whole meshes by center with water and skips shadow casting.
Intersecting transparent triangles can still be out of order.

- 111 renderer cases, 23 SPIR-V modules, 18 core checks, 36 action and sequence tests,
  one Wasm test, 242 runtime cases, strict compilation, 41 Angular cases, production
  bundle, staged replay, 30 guide pages, eight site tests and five corpus checks passed.
- The packaged Play and source-offline Player texture test matched from white (249 each)
  to red (232, 31, 23), including pause, stable sibling and Player restart.
- Release publication of 1,000 animated values over 1,000 commits with a retained
  snapshot measured 11.3 microseconds median and 11.5 at p95. The 108-byte instance
  record shares its draw across differing values. Vulkan tests check warm resource reuse.

## M07 · Verified locally

Vertical visual displacement uses one world-space wave across static and skinned
geometry and shadow passes. It adjusts normals, expands conservative world bounds,
and exempts moving geometry from static occlusion. The instance stride is 112 bytes.
The separate set_surface_height action anchors a solid box's lower face, adjusts the
mesh transform and collider together and rebakes compatible flat navigation cells.
Unsupported physics or navigation combinations fail before committing changes.

- 112 renderer checks including native GPU passes, 23 SPIR-V modules, 82 core tests
  including the animated displacement replay, collision walk, navigation and rollback,
  246 runtime cases, strict Angular compilation and 43 authoring tests passed.
- Eight site tests and five corpus checks passed across 30 documentation pages.
  No separate M07 package was built. Native export is covered again at gate C.

## M08 · Gate C

Set Light changes linear color, intensity and enabled state with transactional shadow
selection. Materials can reflect the environment, project it through a local box probe
or use one horizontal mirror. One clipped, half-resolution opaque pass is capped at
1024 by 1024. It excludes transparent layers, overlays and recursive reflections.
Resolved material metadata now follows streamed models into the resident scene.

- 115 renderer checks including moving planar geometry, clipping and warm resource reuse,
  23 SPIR-V modules, 19 core material tests, 37 gameplay tests, ten bridge checks,
  246 runtime cases, 47 Angular tests, strict compilation and production frontend passed.
- Corrected a PBR test layout to include the new sampler bindings. The exported Player
  needed focus to advance beyond its launch frame. The packaged Editor and source-offline
  Player matched the raised and original plate samples and the reflected green light.
- 30 guide pages, eight site checks and five help corpus checks passed.

## M09 · Gate D

A versioned expression program on a material asset compiles to a fixed set of typed,
backward-only instructions. The GPU executes at most 16 instructions per surface
from eight distinct bound programs per scene. No project code can create shader
stages, descriptors or control flow. The 48 by 48 checkerboard preview is unlit.
Failed compiles retain the latest good preview and block saving.

- The defensive review found a missing aggregate check before material replacement.
  The Editor now validates working and saved documents before publishing. The native
  ninth-variant test confirmed the file, catalog and preview remained unchanged.
- 118 renderer cases including two GPU effects and warm reuse, 23 SPIR-V modules,
  22 core checks, 11 bridge cases, 236 runtime checks, strict compilation, 135 editor
  tests and the production package passed. The bounded table uses one retained allocation.
- Independent export matched both custom effects with unchanged Player binaries and
  unavailable source. The native invalid-edit preview recovery test passed.
- A follow-up review connected otherwise idle time programs to the environmental
  presentation clock. Both cache tests passed. Native idle coverage follows at gate E.
- 30 guide pages, eight site checks and five corpus checks passed.

## M10 · Gate E

All ten milestones passed their local checkpoints. The visual shader editor lowers
version 2 graphs, typed ports and reusable subgraphs through the same compiler as
authored expressions. Legacy mesh tint graphs remain editable. Explicit import copies
a compatible legacy graph without modifying its source. Immutable definitions are
validated at library installation so animated scalar writes never lower a graph.

### Final verification on Windows x64

- The test agent ran the isolated integration suite with 837 engine-core, 340 runtime
  and 68 bridge checks, 118 renderer tests including GPU validation, eight compiler
  packaging cases, four source and staged replays, strict Angular compilation and all
  1,285 editor tests across 148 files. Reruns covered the optimized resolver, the
  presentation clock, six graph API cases and both native runtime Vulkan cases.
- The full Angular sweep found early input access in the effect editor. The repaired
  editor passed the focused tests and the full rerun. The native harness waits for
  the selected mesh Inspector to settle before opening the material editor.
- The standard portable package including the updated help passed all 17 desktop
  cases after reruns. Coverage includes graph create, subgraph, Undo, Redo, save,
  reopen, invalid preview recovery, ninth-variant rollback, legacy PBR, prop workflows,
  time in an otherwise idle scene, and separately launched Players with source offline.
- I compared the package sources to the committed and isolated milestone files.
  The text and graph export reports produced the same samples, with at most 0.6
  channel difference between hosts. The idle-time scene reached RGB (249, 0, 0)
  in both hosts. The three lighting and reflection samples matched exactly.
- The release benchmark with 1,000 animated values and a retained frame measured
  15.6 microseconds median and 20.0 at p95 over 1,000 commits. The 1,000-instance
  batch test verified allocation reuse. It does not measure frame rate.
- The Engine Developer build checked 30 pages across both spaces. Eight static
  site tests and five help corpus checks passed. Game App Developer remains empty.

### Scope and limits

Qualification used isolated engine sources to keep concurrent workspace edits out
of the packages and commits. Fifteen unrelated opt-in checks for timing, audio,
filesystem junctions and Blender were skipped. No installer or installed application
was changed. The portable test builds are disposable. The graph and material limits,
transparency ordering, physical box requirements and horizontal reflection plane are
documented in the Engine Developer guides. No game content was added.
