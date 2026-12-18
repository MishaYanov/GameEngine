# Repository cleanup

**2026-11-30** · Cleanup complete in the working tree on `main`, based on `5c8b8c1`.

- Camera replay fixtures moved to `tests/fixtures/camera-replay/`. Architecture decisions are in `docs/adr/`, with current plans and cited verification under `project-status/`.
- The editor instruction entry points share one rules file. The Codex project configuration and skill and custom subagent discovery paths are in place.
- Retired material and local backups moved into the archive at `D:\Builds\Game Engine Cleanup Archive\20261130-154051-058fdb1d`. The root launcher, installed frontend dependencies, release build cache, and completed installer are available.
- Site verification built and link-checked 29 pages and passed eight tests. Three headless camera replay tests and 46 Python launcher tests passed. The Windows game test executable compiled. Generated outputs were cleared after verification.

The checks cover documentation links, targeted replay behavior, and native test compilation. Interactive Windows Editor and Player behavior was outside this pass.

**2026-12-18** · Feature build cleanup in the working tree on `main`, based on `376b97e1`.

- The launcher’s Rust checks, aggregate test runner and Windows release script use disposable workspaces in `target/feature-work`. Other synchronous checks can use `python -B scripts/feature_build.py run <command>`.
- Jobs remove their workspace on exit. Python checks and the Codex Stop hook recover interrupted workspaces after 24 hours if their ownership marker and lock checks pass. Review the project hook in Codex to enable it. Leave unmarked files, explicit Cargo output and finished release packages alone.
- The five standard suites and the launcher’s Cargo check and Clippy commands passed with existing Rust warnings. Forced failure, interruption, ownership, Windows junction and PowerShell recovery checks passed. The optional native Vulkan suite was outside this run.
- A temporary Windows release produced only the Editor and NSIS installer. The portable launcher passed `--verify` after staging cleanup. Removed the verification package and logs and confirmed the temporary directories were gone.
