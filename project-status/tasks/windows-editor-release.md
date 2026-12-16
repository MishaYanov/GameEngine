# Windows Editor release

## Rusty Crate 0.2.0 Alpha · 2026-12-16

Retained locally at `D:\Builds\Game Engine\Rusty Crate 0.2.0 Alpha`. Rusty Crate is a provisional
distribution name. The installed product identity remains Game Engine. Reviewed the 49 local changes
over `01ee38f`, committed them on `main` as `9dd756e`, then set the Windows version in `08acae9`.
That clean revision produced the standard Windows x64 installer and portable ZIP. Authored formats
remain [v1](authored-formats-v1.md). No code-signing certificate was available. The alpha is unsigned
with online updates disabled. Nothing was pushed or published.

- `build-windows-release.ps1 -Offline -ReleaseVersion 0.2.0` passed. The installer SHA-256 is
  `95307D6E15028DCEE51B58E615BE49021E7C595B878F9BF76D4B4AA3420C2903`.
  See `SHA256SUMS.txt` and `Verification.md` beside the downloads for both hashes and per-case results.
- Silent clean install, upgrade from 0.1.200 with the optional Dashboard, rollback and uninstall passed.
  Used disposable data on the same Windows account and verified restoration of its installer preferences,
  registration and shortcuts. Both versions opened their respective Crossroads copies, rendered Scene
  and Play, stopped, exported and passed offline Player startup and checkpoint checks. The alpha rejected
  old manifests without writes. Both launchers verified their payloads and all 36 offline update checks passed.
- `run-windows.ps1 -Suite Release -RequireClean` returned 44/50 and 45/50, including two successful
  600-second soaks. All five focused retries passed. A final attempt had 47 passes and two failures
  when the user stopped the soak after 25 cycles. All cases passed at least once across attempts.
  Scene right-click and Surface Snap failed in each combined run. Competing input is possible but
  unconfirmed. A clean single run on a dedicated desktop remains open before public distribution.
- The active installation and live projects were preserved. Removed and verified the task-owned
  build, fixtures, temporary installations, captures and caches. The release artifacts remain local.

## Earlier builds

Built and verified locally on 2026-11-25 from the main working tree based on cc0e6b9.

The x64 installer and portable Editor are in D:\Builds\editor\Latest. Start Editor on D.cmd carries forward the previous
portable Editor profile on D:. The installer includes the optional Admin Dashboard.

Ran Cargo clean on the dedicated targets and removed generated legacy Cargo profiles, previous Editor packages, and
staging on D:. Initial cleanup reclaimed 67.9 GiB. Kept the Editor user data, game projects, and offline dependencies.

The official Windows release script verified the embedded frontends and the packaged Player, Agent, and Cinder Oath
files. After the build cache was removed, the portable Editor opened its project screen and showed Open Existing Project
and Create. The installer was built without running a system installation.

Build log and portable startup evidence are under target/windows-editor-release-state.

## Standard and demo profiles

Built on 2026-11-29 from the local main worktree at 0c872ca. This entry supersedes the bundled sample description above.

- Standard ships the Editor, generic Player, and Agent. Native example crates are absent from the runtime dependency
  graph. The New Project picker offers Blank project. The release is in D:/Builds/editor/Engine Packaging - Standard.
- The Windows release script's -IncludeDemoProject option enables native examples in the Editor and Player and adds
  Cinder Oath to New Project. Blank project stays available. The demo package retains native compatibility with Castle
  Offense. The release is in D:/Builds/editor/Engine Packaging - Demo.
- The new installers use separate Windows product identities and default install paths. Both include the optional Admin
  Dashboard prompt. Existing installs were left in place.
- Direct source Player runs with no sample feature use --project <project.json>. The development launcher opts into
  examples for the Editor and Player. Release rehearsal's --native-examples option qualifies sample projects.

Both NSIS installers compiled. The packaged Editor E2E created, played, and exported a blank project from Standard and
a Cinder Oath project from Demo. Both standalone exports rendered a native smoke frame using their bundled Player.
Demo also passed the packaged Game UI authoring E2E. Existing Windows installs were not exercised.

Both Editor and Player Rust profiles and the focused compiler, headless, and Python tests passed. Angular finished
888 of 890, with two unrelated Behavior workspace tests failing to find their reference input. The existing unoptimized
Player also reproduces a Windows process-main stack overflow in its hidden Vulkan smoke. The release smoke passed.
Builds, caches, and desktop test output stayed on D:. Test output is under D:/Builds/qa/Engine Packaging.
