# Windows Editor release

## Installed 0.2.1 Alpha upgrade qualification · 2026-12-18

Upgraded the registered NSIS installation in D:\Builds\editor\Game Engine directly from 0.2.0 to 0.2.1. Installer exit, registry version, Editor version and launcher integrity passed. All 16 common packaged resources matched the portable release. The separate installed portable Editor in D:\Builds\Game Engine\Editor also reports 0.2.1, passed launcher integrity and matched all 18 release files.

The prior local portable build was archived at D:\Builds\Game Engine Cleanup Archive\20261218-0.2.0-portable-editor. Both versions ran the same workflow with disposable copies of the two live v1 projects and isolated profiles. The first baseline Castle run loaded and rendered, but the automation visibility check timed out. A retry confirmed actual presented native frames.

| Project | Entities before and after | Scene draw calls before and after | 0.2.1 Play ticks observed |
| --- | ---: | ---: | ---: |
| Castle / Highlands | 15,142 | 2,281 | 24 |
| Crossroads | 238 | 45 | 26 |

Both projects opened, rendered Scene and Game views, advanced simulation, stopped with authored bytes preserved, saved an object rename, reopened it, exported and ran their packaged Player with the source copy offline. The portable Player passed a native startup smoke test using the same source-run mode as Play Highlands.

All 6,339 original files under D:\GameEngineProjects matched pre-upgrade paths, sizes, last-write times and SHA-256 hashes, including 43 Castle files, 35 Crossroads files and 6,259 Highlands authoring/recovery files. All 150 original Editor and Player profile files also matched. Highlands-Authoring contains source artwork and recovery assets rather than a separate Engine project manifest. These checks verify the saved data was preserved, plus representative project lifecycle and native startup behavior. They do not exercise every gameplay action or load every saved progress file. Temporary verification copies and logs were removed.

## Rusty Crate 0.2.1 Alpha · 2026-12-18

Published [0.2.1 Alpha](https://github.com/MishaYanov/GameEngine/releases/tag/v0.2.1-alpha) as an unsigned Windows x64 GitHub prerelease. The tag resolves to 0279862666880fa960d505cf4195a99c0700ac01. Local packages and verification are retained at D:\Builds\Game Engine\Rusty Crate 0.2.1 Alpha. This pass built and published packages. Installing or upgrading the local Editor was outside its scope.

- Feature commit 43e9297c adds project gameplay authoring and automatic build cleanup.
- The trusted Codex Stop hook deleted its synthetic stale workspace and marker after a real CLI turn.
- Four standard suites passed initially. The Editor suite passed all 1,307 tests with four workers after two timing-sensitive failures during concurrent compilation.
- Windows installer and portable package built successfully. The bundled launcher passed integrity verification. All 18 portable archive files matched their package sources by SHA-256.
- All four public downloads matched local hashes. The release tag was pushed and the temporary verification and build workspaces were removed.
- Optional native Vulkan tests and installer lifecycle qualification remain outside this release verification.

## Local alpha refresh · 2026-12-16

Installed the rebuilt 0.2.0 portable Editor and Player in `D:\Builds\Game Engine\Editor`.
The build used the local working tree including the alpha authoring fixes, with `94978861`
as HEAD during the successful build. It also includes materials and environment work in that
tree. GitHub's `v0.2.0-alpha` prerelease still identifies the earlier public build.

The offline portable build passed. The installation matched its package by size and SHA-256,
including the refreshed Engine Developer workspace help. Before and after inventories agreed on
paths, sizes, hashes and last-write times for all 78 Castle and Crossroads files.
Rebuilt and link-checked the 30-page documentation site. No application launches or
additional test suites were part of this update.

- Editor SHA-256 `C6B721AA588FD1B74255E64E629B4C9CD19756C84CE1B2932C4B545935ABCD71`
- Player SHA-256 `8D4A221D2BF3BBAEA8CD799D92726702038D8A38CB08BC803E39810FB4E192FC`

## Rusty Crate 0.2.0 Alpha · 2026-12-16

Retained locally at `D:\Builds\Game Engine\Rusty Crate 0.2.0 Alpha`. Rusty Crate is a provisional
distribution name. The installed product identity remains Game Engine. Reviewed the 49 local changes
over `01ee38f`, committed them on `main` as `9dd756e`, then set the Windows version in `08acae9`.
That clean revision produced the standard Windows x64 installer and portable ZIP. Authored formats
remain [v1](authored-formats-v1.md). No code-signing certificate was available. The alpha is unsigned
with online updates disabled.

Published [Rusty Crate 0.2.0 Alpha (name pending)](https://github.com/MishaYanov/GameEngine/releases/tag/v0.2.0-alpha)
as a GitHub prerelease. Only the annotated tag `v0.2.0-alpha` was pushed. It resolves to the build
commit `08acae958646cce5bd7ebb170f147a1ea984e2f7`. Remote `main` stayed at `01ee38f`.

- Replaced the 0.1.0 portable installation at `D:\Builds\Game Engine\Editor`. The Editor reports
  0.2.0. All 15 files, including the native Player, matched the release ZIP by size and SHA-256.
  Before and after inventories matched for all 6,339 files under `D:\GameEngineProjects`, including
  43 Castle files and 35 Crossroads files. Compared paths, sizes, hashes and last-write times.
- Verified the public release page and streamed all four downloads without credentials. SHA-256
  matched for the installer, portable ZIP, checksums and verification report. The public filenames
  use a hyphen in Rusty-Crate. The public checksum list and report use those names.
  Removed the temporary staging directory and rollback copy after verification.
  No applications were launched or E2E checks repeated during installation and publication.

### Earlier build and qualification results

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
  unconfirmed. Reproduce both failures on a dedicated desktop before stable qualification.
- Removed the task-owned build, fixtures, temporary installations, captures and caches.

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
