# Runtime materials and visual effects

Started 2026-12-16 on local main at 7cf6bd5. The primary agent coordinates the
[ten milestones](../roadmaps/runtime-materials.md) and independent acceptance checks.

## M01 Â· In progress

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

## M02 · In progress

The next checkpoint adds cataloged definitions and typed per-object overrides. Verify shared
defaults, change propagation, reimport and independent export across two scenes before gate A.
M03 through M10 remain open.
