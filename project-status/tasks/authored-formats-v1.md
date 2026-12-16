# Authored formats v1

Updated 2026-12-16 by Codex on local `main` at `e24ab84`. Changes are in the working tree alongside earlier
Editor, scripting and collider work. No commit or remote publication.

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

Next verification is to rerun `apps/editor-e2e/run-windows.ps1 -Suite Core` and the listed qualifications in a
dedicated signed-in Windows session where the disposable Editor and Player can own foreground input. Keep the
focus checks enabled. No Computer Use session or manual desktop operation was used.
