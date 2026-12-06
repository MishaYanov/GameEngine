# World design engine qualification

Use the engine-only Windows portable package and the matching Player for the reference workflow. Store build output, fixture copies, logs, and captures in an isolated run directory on D:. Record the source SHA, Editor and Player hashes, fixture hash, fixed-step rate when applicable, graphics settings, dimensions, driver, GPU, and CPU before comparing results. Keep the existing installed Editor and live projects outside the fixture.

## Gate A. Baseline

1. On the committed baseline, run `python -B test_all.py`. Build a stock package with `apps/editor-host/build-windows-release.ps1 -PortableOnly -Offline` and a new output directory. Run the native asset reimport test `native_asset_reimport_promotes_candidates_only_after_successful_publication` and the native viewport case `Native Play renders normal UVs, mirrored tangents, and reflected instances` with the Vulkan screenshot layer.
2. Run the stock release profile, First Playable journey, and fresh world creation qualification. Verify stock package and bundled Player identity, saved data after reopen, a presented Game frame, and an exported project from a separate directory. Use the [existing Windows test harness](../../apps/editor-e2e/README.md) to isolate WebView2 and Player state.
3. For the camera reference case, use a fixed camera and two FOV values at the same pose, aspect ratio, and scene state. Record the same traversal in Editor Play and the exported Player using the engine replay path. A startup smoke run and a headless state comparison each cover only their own path. Record a baseline result for measured placement, optical comparison, and traversal where executed, and identify any missing native evidence.

## Each delivered milestone

1. Qualify authored behavior in a fresh project through the actual Editor. Exercise revisions, Undo/Redo where appropriate, save, reopen, and older saved values. Test malformed or stale input, invalid asset references, and resource budget checks at the boundary that owns them.
2. Run the affected Rust and Angular suites. Use headless or CPU tests for deterministic simulation and injected errors. Use the stock native package for visual, audible, and device-specific assertions. Export to a disposable directory and run with isolated profile paths and packaged dependencies. Test the actual feature result, such as measured projection, a collision outcome, or a presented resource transition.
3. Compare the feature on a matched workload in visible Release builds. Capture cold and warm runs separately where relevant. For frames, report median and p95, plus the maximum presentation gap. For storage and streaming, record peak and settled memory with logical ownership separated from process and GPU allocations. Repeat comparable timed runs and report missing GPU timestamps explicitly.
4. Close the milestone after the assigned reviews, fixes, and regression checks. The handoff names the checked revision and fixture, commands and results, known constraints, and the next executable step.

## Gate B. Final release

Run the aggregate suite on the final integration revision and build a new matching Windows package. Use independently authored fixtures for these routes.

| Fixture | Engine behavior to prove |
|---|---|
| Architectural blockout | Build with primitives and reusable props, measure a threshold, compare projection, and repeat the route after export. |
| Rural settlement | Sculpt and paint terrain, compare drainage and erosion, visit a slope and bridge, verify water surfaces, and reload seeded vegetation with manual overrides. |
| Living environment | Compare materials and shadows on a fixed route, walk through exposure and volumetric transitions, trigger weather and animation, and hear spatial and room effects. |
| Streamed world | Replay a route in both hosts, compare LOD and occlusion, unload and revisit an animated prop, observe residency and memory ceilings, and recover from a missing region in a disposable copy. |

Run each export from an independent location with its bundled Player. Retain fixture hashes, versioned traces, matched captures, and performance summaries. Compare final results with the appropriate baseline workloads and document the supported hardware and project limits. [Repository checks](../../docs/testing.md) · [Performance measurements](../../docs/performance-baseline.md)

The packaged Windows tests use the test harness environment documented in the [Editor E2E guide](../../apps/editor-e2e/README.md). Run the following files serially with `node --test --test-concurrency=1` so native keyboard focus belongs to one fixture at a time.

| Fixture | Native test |
|---|---|
| Architectural blockout | [Measured threshold, study cameras, and replay](../../apps/editor-e2e/architectural-gate-qualification.test.mjs) |
| Rural settlement | [Terrain, hydrology, vegetation, and traversal](../../apps/editor-e2e/rural-settlement-qualification.test.mjs) |
| Living environment | [Lighting, animation, environment cues, and audio output](../../apps/editor-e2e/living-environment-gate-qualification.test.mjs) |
| Streamed world | [Region recovery, animation phase, and visibility during replay](../../apps/editor-e2e/animated-region-qualification.test.mjs) |

Record audio pacing separately with Vulkan screenshot capture disabled. Interpret WinMM completion and underrun counts as device lifecycle evidence. Direct listening or a process-scoped audio capture is needed to verify audible consistency. Record whole-process and driver memory separately from the authored residency counters.
