# Rust workspace optimization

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
