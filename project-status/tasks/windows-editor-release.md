# Windows Editor release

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
