# Project gameplay modules

17 December 2026 · Engine · local changes on main at 376b97e1 · authoring and Windows qualification

Goal: run two independent game projects through one stock Editor, compiler, headless runner and Player. No change to the installed products, live game, or earlier linked example.

## Follow-up scope and verification

The seven follow-up checks cover checkpoint relaunch, a clean Windows host, creation, debugging, automatic reload, SDK teaching material and a standard distribution. This work is local. Preserve the staged baseline and unrelated work when resuming.

- New Project offers two embedded [starters](../../examples/project-gameplay/templates). Game → Project Gameplay… creates one in an existing clean workspace, with a revision and generation check. The native authoring path protects existing settings and files. Runtime Inspector displays committed integer values, diagnostics and reload count for the current Play run.
- [Automatic reload](../../crates/gameplay-catalog/src/project_gameplay/reload.rs) watches only the game-wide Rust module and sibling files in ordinary Editor Play. A worker compiles stable source snapshots. The simulation validates replacement code and retains run state. Entry effects apply when the scene next loads. Attached object scripts, recording, replay and the exported game keep fixed code.
- [Game App Developer guide](../../docs/game-app-developer/index.md) and both templates ship under `release/gameplay`. The standard Windows build checks every copied file. The static build checked 30 pages and passed nine site tests. The two examples and two starters compiled to Wasm and their entry points ran with SDK packets.
- The installed Player supports `--playtest-checkpoints` alongside `--replay-playtest` to exercise the same disk checkpoint, restore and scene adoption code in a separate profile. Ordinary replays ignore saves. The second trace must start in the saved scene. The default [clean host check](../../examples/project-gameplay/verify-clean.ps1) refuses detected developer tools. The explicit `-IsolatedPath` option runs a local rehearsal with a fresh profile and System32-only PATH. Windows Sandbox is unavailable here and Hyper-V denied VM enumeration.
- Focused checks passed 13 launch tests, the Player disk test, five wizard tests including real starter Play, the template wire test and nine compiler and packaging tests including hot reload. Source and staged headless traces agreed. The combined run passed 1,307 Editor, 17 Admin and 174 Python tests plus Rust doc tests. A temporary Crossroads rename failed under sandbox permissions. The full Rust rerun passed 2,300 with 57 ignored. Five focused UI tests also passed after the monitor polling fix.

## Windows follow-up results

- Each release variant opened both projects in one Editor process, stopped, reopened and exported them. The 545-tick replays matched all six checkpoints per game and Stop preserved authored bytes. Portable PID 48792 used Editor SHA-256 `0a40ffebc51de5b8ac6c5088151400dac46afd12c1cd19415b99a953a06351b6`. Installer staging PID 46540 used `9d7c5ca7cdfc97385b54d4cbf8db8b22c56daf04d03c269822f6dc1e4080d7f7`. Every export used Player `f0322929ab0d809403c98b11383e62b7dbd9ab5ac99814694564c29318534915`. The two different module hashes matched the original proof below.
- Both native Editors created Counter, displayed live values, continued on a bad edit, applied two valid edits to the entry and sibling files within the same run and cleared the monitor on Stop. The existing-project flow cancelled cleanly, then added and played Blank.
- With both source directories unavailable, Paint Rooms returned with one reward. Signal Tower saved score 3. A fresh Player process restored 3 with no input. An ordinary replay started at 0 and left the checkpoint byte-identical and ordinary save folder absent. The extracted ZIP passed all four processes again. These checks use replay input and a separate disk profile.
- Both staged launchers and the extracted portable launcher passed `--verify`. Local Windows x64 artifacts in `target/project-gameplay-release` are the portable ZIP, NSIS setup executable, clean-host ZIP and SHA256SUMS.txt. The installer was built and its staged payload tested. Nothing was installed, signed for release or published. Removed temporary `target/stock-modules` and confirmed absence.
- **Pending independent check** — The strict script rejected this development host as intended. Extract `Clean-Player-Checks.zip` on a clean Windows x64 machine with Vulkan and run `powershell.exe -NoProfile -File .\verify-clean.ps1` from the extracted folder. A clean machine or VM was unavailable locally.

From a fresh PowerShell session in the repo root with dependencies cached, run the following to reproduce the release checks. The first installer build may need to fetch NSIS tools. Set the Vulkan layer path to the local SDK if needed.

```powershell
$root = Join-Path (Get-Location) 'target/stock-modules'
New-Item -ItemType Directory -Force "$root/tmp" | Out-Null
$env:TEMP = $env:TMP = "$root/tmp"
$env:CARGO_TARGET_DIR = "$root/cargo"
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:ENGINE_LOG_DIR = "$root/logs"
$env:VK_LAYER_PATH = 'C:/VulkanSDK/1.4.357.0/Bin'
$env:CI = 'true'
$env:PYTHONDONTWRITEBYTECODE = '1'
$env:CARGO_BUILD_JOBS = '10'
./apps/editor-host/build-windows-release.ps1 -Offline -PortableOnly -OutputDirectory "$root/portable" -CargoTargetDirectory "$root/cargo"
./apps/editor-host/build-windows-release.ps1 -Offline -OutputDirectory "$root/installer" -CargoTargetDirectory "$root/cargo"
foreach ($variant in 'portable','installer') {
    $env:GAME_ENGINE_EDITOR_E2E_PACKAGE = "$root/$variant/Editor"
    $check = Start-Process -FilePath "$root/$variant/Editor/game-engine-launcher.exe" -ArgumentList '--verify' -WindowStyle Hidden -PassThru -Wait
    if ($check.ExitCode) { throw 'Launcher verification failed' }
    node examples/project-gameplay/authoring.mjs $env:GAME_ENGINE_EDITOR_E2E_PACKAGE
    node examples/project-gameplay/native.mjs --replay --clean-kit
}
$env:RUST_TEST_THREADS = '4'
cargo test --workspace --all-targets --offline --locked --no-fail-fast
cargo test --offline --locked -p game --test launch_options
cargo test --offline --locked -p app --test editor_workspace gameplay_starter -- --include-ignored
cargo test --offline --locked -p app --lib project_template_wire_names_are_explicit_and_default_to_blank
```

## Decision and scope

- Use `gameplay_module: "project"`. The fixed-step game rules live in `assets/gameplay/main.rs` with optional sibling Rust files. The existing object scripts have an owner-scoped hook. A new game-wide hook can read declared objects and input, use run progress and submit one validated batch across objects. A linked Rust factory would require a different host build for every game.
- [SDK](../../crates/script-sdk/src/gameplay.rs) and script-runtime implement versioned bounded Wasm. [Catalog](../../crates/gameplay-catalog/src/project_gameplay/mod.rs), bridge and compiler resolve authored or packaged bytes and check dependency receipts. Export includes `assets/gameplay/main.wasm` and omits gameplay sources. Existing object script packaging conventions are unchanged. Projects without modules and existing linked modules retain their paths.
- Engine-core applies entry changes on a private scene candidate and commits progress and world actions together during updates. Editor UI and runtime can bind named progress values. Headless reports committed values. Player owns opt-in versioned local [checkpoints](../../apps/game/src/project_checkpoint.rs) keyed by project name and save ID. Replay, smoke and Editor runs are transient.
- In `gameplay_settings` declare up to 32 actions, 64 object keys and optionally a stable `save_id` with positive `save_version`. Use `Gameplay::enter` for visual restoration and `update` for rules. Up to 128 integer values and 32 commands per call. Save and travel require separate steps. F10 starts a fresh run and the prior disk checkpoint lasts until the next save. No arbitrary native plug-ins, Cargo dependencies or save migrations. Only compile trusted project source. The Rust compiler can read host files at compile time.

## Reproduce on Windows

Use the workspace build prerequisites, installed Rust toolchain with `rustup target add wasm32-unknown-unknown`, cached locked Cargo dependencies, Node, package lock installs in apps/editor and apps/admin-dashboard, Python, WebView2 and Vulkan. From checkout root in PowerShell 7.4+ run [build.ps1](../../examples/project-gameplay/build.ps1) with `. ./examples/project-gameplay/build.ps1` for the four proof hosts. It sets the task output and temporary directories under D: and embeds the production frontend. The author needs rustc. The exported Player only needs the packaged game and normal platform runtime.

```powershell
./examples/project-gameplay/build.ps1 -All
node examples/project-gameplay/fixtures.mjs
node examples/project-gameplay/verify.mjs
node examples/project-gameplay/native.mjs --replay
cargo test --offline --locked -p compiler --test project_gameplay_package --test rust_script_package --test playtest_identity -- --include-ignored
cargo test --offline --locked -p engine-core --test game_progress_api --test game_session_api --test scene_flow_api
cargo test --offline --locked -p game --bin game project_checkpoint
python -B test_all.py
```

For the broader build, the same environment and Editor TAURI_CONFIG were used with `cargo build --workspace --offline --locked --features app/custom-protocol`. From apps/admin-dashboard run `node node_modules/@angular/cli/bin/ng.js build admin-dashboard --configuration production --output-path "$root/admin-dashboard"`, then from the repo root:

```powershell
$env:TAURI_CONFIG='{"build":{"frontendDist":"../../../target/stock-modules/admin-dashboard/browser"}}'
cargo build --offline --locked -p engine-admin --features desktop,custom-protocol
```

## Original proof evidence before the authoring follow-up

- The generated [projects](../../examples/project-gameplay/fixtures.mjs) use the same cube primitive. [Paint Rooms](../../examples/project-gameplay/paint/main.rs) uses W S W W S. Sample Azure, apply to the seal, enter the hall sensor, return to the painted seal at tick zero, confirm with one reward. [Signal Tower](../../examples/project-gameplay/signal/main.rs) uses W W W S W. Lamp progress goes 0 → 1 → 0 → 1 → 2 → 3 and completes. Source and staged headless replays match all six checkpoints per game, including values, HUD, scene state hash and material assertions.
- Unsupported ID, missing target, no-module fallback, stale source receipts, packaged artifact checks, failed transaction rollback including the last checkpoint, and legacy object scripts covered. Eight compiler tests including opt-in tests passed. Workspace rerun with `$env:RUST_TEST_THREADS='4'; cargo test --workspace --all-targets --offline --locked` passed 2,290 with 54 ignored after a temporary Crossroads rename failed in the first combined run. Rust doc tests, 17 admin tests and 174 Python tests passed.
- The full `-All` build passed including Editor, Player, compiler, headless runner, authoring worker, Admin desktop, production frontends and the development design guide. Both headless and native replays passed again on this build.
- Native `--replay` passed. The same Editor process (47212) opened, played, stopped, reopened and exported both projects. Checks matched the initial state on fresh Play and byte hashes of authored inputs after Stop. The two installed copies of the bundled Player (48988 and 39908) matched each game's six scene, HUD, score and completion states in order and exited successfully. Both original project directories were renamed and each Player ran with an isolated profile and only System32 on PATH. These are 545-tick portable input replays, not physical device tests. The machine has a development toolchain installed.
- SHA-256 of the tested Editor was `1e8bbc3c83024e5d8eba862665301421cfe8a0cb3af10e089569a75148161a98`. Both exported Players matched the bundled `b1fe65a867461c968aa5bead856586c558e55c7d5cdc1e14d4eee7209debd535`. Paint Rooms Wasm was `59ca3ce5c9ff345e0f637747e1bd39e999157331803d2578627115dd9faf8ec8`. Signal Tower Wasm was `b71e003ee8a86bd95186ab02281fc524ddfe603e9154627c9cbf1ba67ffba4c0`.
- All 1,301 Editor tests passed after a material preview timing failure in the combined runs. From apps/editor the rerun used `node node_modules/@angular/cli/bin/ng.js test editor --watch=false --runner-config="$root/vitest.mjs"` with disposable `export default {test:{maxWorkers:4}}`. The design guide also built with `node node_modules/@angular/cli/bin/ng.js build design --configuration development --output-path "$root/design"`.
- The Player disk test passed on an isolated profile. It wrote and reopened a checkpoint, checked separation by project and slot, rejected incompatible versions and preserved corrupted bytes. The extra interactive run could not acquire Windows foreground for keyboard input. The follow-up above verified process relaunch with replay input. A physical keyboard run remains untested.

## Project adoption

Give each project a unique stable save ID if it needs persistence, declare its own actions and objects and implement restoration in its entry hook. Use the fixture generator to see the manifest and input profile together. No per-game host rebuild or gameplay registration is needed. Keep the stock Editor and Player together when packaging. This work used local development binaries and production web bundles. No release installer was published or installed.
