# Rust workspace optimization

## 2026-12-16 · Workspace cleanup and development build

Codex completed this pass on local `main` at `e24ab8454120b690ba76e3263b92023c9e258c59`.
The changes are unstaged alongside the [earlier seven fixes](editor-to-vulkan-and-project-json.md).
The goal was to retain the two working maps, clear generated data, and limit refactoring to demonstrated
problems. The author wants the current development format until release. No compatibility writer was added.

### Projects and installation

- `D:\GameEngineProjects` contains two project manifests. Castle is `castle_map_rev0` with 15,142 entities.
  Its scene and manifest hashes are unchanged. Crossroads is the world drawing project with 238 entities,
  four terrain tiles and a river. All 35 files match the verified December 14 project archive. All 65 assets
  across the two projects matched their catalog sizes and SHA-256 hashes.
- The December 9 Editor rejected the Crossroads surface field. The current portable build is active at
  `D:\Builds\Game Engine\Editor`, the existing shortcut path. All 15 files match the tested package.
  The previous installation, GG, older test projects and unique warehouse art are recoverable under
  `D:\Builds\Game Engine Cleanup Archive\20261216-engine-review`. Original art, release installers and
  source-controlled fixtures were preserved.
- With the Editor closed, the recent-projects list was updated on a copy of its local settings. A fresh
  read of the installed data through the Angular reader accepted Crossroads and Castle. The Castle
  entry and nine unrelated keys were unchanged. No visual launcher check followed the update.
- Removed about 31.8 GiB of earlier generated outputs and engine caches. Cleared regenerated caches,
  removed the temporary settings copies and verified that `target/quality-20261216` was gone.

### Changes and checks

- The [Assets panel](../../apps/editor/src/app/modules/editor/workspace/assets-panel/assets-panel.ts)
  reuses references across selection changes. Terrain and water now appear in usage and missing-reference
  results. The [Crossroads desktop case](../../apps/editor-e2e/crossroads.test.mjs) checks the catalog IDs.
- [Dependency inspection](../../compiler/src/dependencies/catalog.rs) resolves script headers on demand,
  once per pass across owners and prefabs. On an i7-13700K in the unoptimized Rust test profile with
  16 owners and 128 unused scripts, median inspection fell from 38.10 ms to 1.78–1.89 ms. Five runs used
  three warmups and 25 inspections each. Small catalogs showed no consistent improvement. This measures
  dependency inspection only. The Vulkan pipelines and scene format were left intact.
- The [compiler process](../../crates/gameplay-catalog/src/project_scripts/compilation.rs) now limits
  inherited variables and drains diagnostics while retaining 16 KiB. Rust compilation still has host
  filesystem access. [Save All](../../apps/editor-host/src-tauri/src/editor/documents/dependent.rs)
  enforces cumulative backup bytes, encoded journal bytes and scene-count limits before publication.
- `python -B test_all.py` passed all groups. Rust had 2,184 passes and 45 ignored. Angular passed 1,226
  Editor and 17 Admin tests. Python ran 167 with one skip. Eight opt-in Vulkan checks passed.
  All nine targeted Windows cases passed across runs. Crossroads creation initially received an extra
  character in the destination path and passed twice in isolation, including the new usage assertion.
- Copies of both projects entered and stopped Play with unchanged manifests, startup scenes and catalogs.
  Vulkan reported 2,281 Scene and 1,850 Game draws for Castle, 45 and 27 for Crossroads.
  These checks qualify a local development build. The [release checks](editor-to-vulkan-and-project-json.md#remaining-release-work),
  including the full Windows soak and installer lifecycle, remain separate.

## 2026-11-28 · Earlier Rust package review

**Goal** · Review each Cargo package and remove avoidable work while preserving public APIs, file formats, and gameplay
behavior.

**Checkout** · Local `main` at `0c872ca`, inspected 2026-11-28. The working tree and index contain separate editor,
collider, script, and renderer work. The optimization changes are local and unstaged.

**Acceptance** · Review public entry points before their helpers, cover each package, validate the changed paths through
Cargo, and exercise the affected Vulkan path on the native smoke fixture.

**Status** · Reviewed all 16 Cargo packages and changed 14. The optimization regressions and native checks passed. Two
assertions outside the changes still fail in the current checkout.

| Package                         | Local change                                                                                                         |
|---------------------------------|----------------------------------------------------------------------------------------------------------------------|
| `engine-core`                   | Count serialized event bytes without a JSON buffer and use a cursor search to read retained events.                  |
| `runtime`                       | Visit only distinct images referenced by the selected mesh, in source order.                                         |
| `renderer`                      | Reuse skin palette scratch and validate shared matrices once per frame while checking every mesh's joint influences. |
| `bridge`                        | Share one checked catalog during scene animation preparation.                                                        |
| `compiler`                      | Load the asset catalog once per preflight pass, at its first use.                                                    |
| `engine-logger`                 | Reuse the redaction lookahead and format thread labels directly into the bounded output.                             |
| `engine-admin`                  | Count record bytes without making JSON copies and retain sizes for eviction.                                         |
| `authoring-agent`               | Select and sort only the ranking prefix used by lexical and hybrid retrieval.                                        |
| `gameplay-catalog`              | End maze route search on first discovery and keep bounded visitation storage on the stack.                           |
| `cinder-oath-gameplay`          | Deserialize settings directly from the borrowed project JSON value.                                                  |
| `engine-script-runtime`         | Bounds-check script responses before allocating and copy the response once.                                          |
| `engine-script-sdk`             | Reserve the exact response packet size before encoding.                                                              |
| `game`                          | Skip temporary action allocation for unchanged typed input samples.                                                  |
| `engine-headless`               | Move recorded input and audio events into the report.                                                                |
| `app`, `authoring-agent-worker` | Reviewed native host, worker, and transport entry points. No changes.                                                |

## Verification

- `cargo test -j 1 --workspace --all-targets --all-features --locked --offline --no-fail-fast` ran after the editor
  production bundle was built with `npm.cmd run check:production`. It reported 1,495 passing, 6 failing, and 31 ignored
  tests. One Cargo job avoided the Windows paging-file limit hit by the first parallel build.
- All four failing localhost tests passed when rerun outside the sandbox. The opt-in native Player animation test also
  passed with default settings on the GeForce RTX 4070. It exercised shared palette packing, preview, and four resource
  retirement cycles. The observed counts after retirement were two live instances, four palette matrices, and five GPU
  resources.
- Workspace Clippy finished with existing warnings. The eight focused event-journal tests, `engine-script-sdk` check for
  `wasm32-unknown-unknown`, and Git whitespace checks passed.
- The native `game` example `renderer_smoke` passed resource accounting, instanced draws, resize, and shutdown after
  relinking just the example with `-C link-arg=/STACK:8388608`. The default Windows debug example hit a main-thread
  stack overflow. The workspace settings were left as they were.

## Remaining verification limits

- [Editor gameplay metadata test](../../apps/editor-host/src-tauri/tests/unit/commands/tests_gameplay_metadata.rs#L11)
  expects two registered modules. The local Castle Offense change registers a third. Reconcile the test with the Castle
  Offense change before rerunning the workspace suite.
- [Renderer lighting API test](../../crates/renderer/tests/lighting_api.rs#L19) expects 784 bytes. The committed uniform
  also carries a 64-byte fog block and occupies 848 bytes. Reconcile the assertion with the Rust and shader layout
  before rerunning the workspace suite.
- This pass verified behavior and resource accounting. It did not collect paired timing or memory benchmarks against the
  original checkout.
