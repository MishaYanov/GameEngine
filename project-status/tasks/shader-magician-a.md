# The Shader Magician A · Project-owned gameplay

17 December 2026 · Runtime and compiler · Local proof on `main` at `376b97e1060f8e2c541434ff7cd3e850637697f2` plus
[examples/two-room](../../examples/two-room). See the [audit](shader-magician-audit.md). No stock host, installed
product, game checkout or public release changed. The fixture and this handoff need to travel with the base revision.

## Decision for the proof

**A linked game crate requires matching custom Editor, compiler, headless and Player builds.** This is a private
qualification build. The game team still owns the distribution decision. The stock catalog rejects an unregistered ID.

The [Wasm SDK](../../crates/script-sdk/src/lib.rs) exposes settings, referenced transforms, input and hit callbacks,
owner commands, widget callbacks and per-attachment state. It lacks a shared run progress transaction, targeted writes to
another mesh and a progress-backed HUD projection. An extension would need bounded typed state, target permissions,
rollback and scene/HUD lifetime rules in the guest and host ABI. The existing [native contract](../../crates/engine-core/src/simulation_session/gameplay.rs)
already supplies these operations to trusted code. It has no Wasm isolation.

[prepare.py](../../examples/two-room/prepare.py) copies tracked engine inputs and the fixture into a new build tree.
Only the copy gains the crate dependency, descriptor and factory arm in [gameplay-catalog](../../crates/gameplay-catalog/src/lib.rs).
[Compiler preflight](../../compiler/src/preflight.rs) and all three runners resolve `two_room` there. The packaged
Editor copies its matching `release/player/game.exe` into the export. Rules are linked into that executable.
Projects without a module retain the existing fallback.

[fixture.py](../../examples/two-room/fixture.py) generates the project at `target/two-room-a/engine/examples/two-room/project`.
The stock cube stands in for pending art. [paint.rs](../../examples/two-room/src/paint.rs) reads the authored
`paint_azure` binding, presses and trigger edges. `GameModuleFactory::create_progress` creates one typed run.
`plan_with_progress` queues `push_progress`, `SetMaterial` and `RequestScene`. The arrival sensor restores the
bucket and seal from committed state. `status_in_world` projects the sample, live seal material and reward to the
standard gameplay HUD. W and S are fixture controls. No ray targeting, custom widget or disk save is implied.

## Reproduce on Windows

Use a D drive checkout, PowerShell 7.6, Rust/Cargo 1.97.1 MSVC, Python 3.12, Node 26, WebView2 and Vulkan.
For empty dependency caches run `cargo fetch --locked --target x86_64-pc-windows-msvc` and `npm ci --prefix apps/editor`
first. This run used previously installed dependencies. Start at the engine root with `target/two-room-a` absent.
The native check uses the interactive desktop and sends W/S to the disposable windows.

```powershell
pwsh -NoProfile -File examples/two-room/build.ps1
$env:VK_LAYER_PATH = 'C:/VulkanSDK/1.4.357.0/Bin'
node examples/two-room/native.mjs
```

[build.ps1](../../examples/two-room/build.ps1) contains the exact Angular build, isolated Cargo environment and locked
build/test commands. [verify.mjs](../../examples/two-room/verify.mjs) runs compiler staging and headless replay of
successive input prefixes against both project trees. [native.mjs](../../examples/two-room/native.mjs) assembles
the portable test Editor, plays, stops, exports and launches the exported Player. Re-run these Node checks independently
while the build tree exists. All generated projects, hosts and logs under `target/two-room-a` are disposable.

## Results

Fresh isolated build passed. Rustfmt and Node syntax checks passed. The two [fixture regressions](../../examples/two-room/src/tests.rs)
and nine engine progress/module tests passed. Removing `seal` from a scene copy rejected the action with a missing
target error. Typed progress and the entire render document, including the bucket, matched their pre-action values.
Two round trips and repeat application preserved exactly one reward.

The following settled state matched in source and staged headless Play, native Editor Play and the exported Windows
Player. The Editor reported viewport draws and live status. Player evidence comes from its window title. Headless
hashes cover project and render scene only. The HUD independently checks the typed sample and live material.

| Input | Room | Sample | Live detail | Rewards | Complete | Headless fixed steps | Headless hash |
| --- | --- | --- | --- | ---: | --- | ---: | --- |
| Start | studio | Empty | Seal gray | 0 | no | 1 | `1a13cc3a5fa09ad5` |
| W | studio | Azure | Seal gray | 0 | no | 2 | `1a13cc3a5fa09ad5` |
| S | studio | Azure | Seal Azure | 1 | no | 3 | `5981362dfc819ea7` |
| W | hall | Azure | Hall arrived | 1 | no | 5 | `bf12c7817b40e91f` |
| W | studio | Azure | Seal Azure | 1 | yes | 7 | `5981362dfc819ea7` |
| S | studio | Azure | Seal Azure | 1 | yes | 8 | `5981362dfc819ea7` |

- Compiler staging and headless startup rejected `missing_rules` with `Unsupported gameplay module "missing_rules"`.
  Both accepted the no-module copy. Editor Stop returned cleanly to Edit, both scene files and the manifest were
  byte-identical, and reopening and playing again reproduced Start.
- Editor export produced the manifest, catalog, two scenes, cube, two text files and the byte-identical bundled
  Player (SHA-256 `6474ffc49366553106c5e426da1f3faeee43ef8ebed30ee6d44fa844b3824899`). It exited 0 after the
  route from an isolated working directory with its source project renamed and only System32 on PATH. No sources or
  compiler shipped. Rust remained installed on the test machine. A clean machine, release optimization and pixel
  comparisons remain unverified.

## M0 and dependent work

Decide whether to maintain a private host set before adopting this route. If accepted, pin the engine and game
revisions, supply the trusted crate from the game checkout, register its descriptor and factory together, and build
and qualify all four hosts as a unit. Replace the test-only source substitution with maintained build wiring. Preserve
Main and Credits and substitute stable game IDs and catalog assets. Keep the route as a package regression.

E still needs durable entrance snapshots. F needs custom UI bindings. **G has a concrete first-frame risk.** An early
Editor observation on return showed score 1 with gray material before the arrival step. The settled checks wait for
the trigger. The current factory lacks a progress-aware pre-presentation action hook. Check prepared scene data in
both native hosts and capture the first frame before relying on trigger-based restoration.
