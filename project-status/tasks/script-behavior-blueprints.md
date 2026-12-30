# Script behavior blueprints

28 December 2026 · Engine · local work on `main` at base `f65e4a26`.

## Scope and acceptance

Allow project Rust scripts to share an immutable perception policy while each actor retains its own pursuit
memory. Check that a script can use the API in a compiled gameplay module, and that visibility, sound, brief
loss of sight, blocked destinations and multiple-corner routes behave predictably. Preserve the existing
Wasm packet and save contracts.

## Local implementation

- [Behavior SDK](../../crates/script-sdk/src/behavior.rs) exports a typed blueprint, 3D sphere contacts,
  per-actor awareness and fixed-step intents. A noise can trigger investigation without extending visual
  pursuit. Scripts choose the sound origin, attack policy, animation and where to persist state.
- The routing function returns a first hop using at most 16 authored corners. The caller checks body
  clearance along each candidate segment. Endpoint projection alone cannot establish a clear path.
- [SDK source list](../../crates/script-runtime/src/lib.rs) and [compiler](../../crates/gameplay-catalog/src/project_scripts/compilation.rs)
  stage the same behavior module for gameplay and attached Rust scripts. Rebuild authoring tools to compile
  new source using the API. Packaged Wasm carries the implementation. No distribution was installed or published.

## Verification

- All 28 tests passed under `python -B scripts/feature_build.py run cargo test -p engine-script-sdk -p engine-script-runtime -p gameplay-catalog --offline --locked --all-targets -- --include-ignored`.
  These include the [seven SDK checks](../../crates/script-sdk/tests/behavior.rs) and a real two-file
  gameplay source build and invocation on `wasm32-unknown-unknown`.
- The three affected crates passed formatting. SDK Clippy passed with warnings denied.
- Workspace Rust checks with `--offline --locked` passed. The all-targets run passed 2,321 and skipped
  60 opt-in cases. The Rust documentation run found zero runnable examples.
- Pending integration check for a rebuilt Editor and exported Player. Compare the same authored collision
  layout, loss of sight and detour in both hosts. No interactive Editor or Player parity claim.
