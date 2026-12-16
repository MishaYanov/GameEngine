# Runtime materials and visual effects

Started 2026-12-16 on local main at 7cf6bd5. The primary agent coordinates the
[ten milestones](../roadmaps/runtime-materials.md) and independent acceptance checks.

## M01 Ãƒâ€šÃ‚Â· In progress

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

## M02 Â· Gate A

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

## M03 Â· In progress

Environmental time is staged alongside gameplay. Qualify pause, fractional progression,
weather, opted clips and particles, replay and exported behavior. M04 through M10 remain open.
