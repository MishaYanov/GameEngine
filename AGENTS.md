# Documentation maintenance

For documentation work, inspect Git history and the current Git tree, including staged, unstaged, and untracked changes. Use `docs-site/docs-state.json` to record the last inspected commit and pending documentation changes. That checkpoint is an inspection baseline, not proof that documentation matches the commit.

Update documentation only when the user explicitly commands an update. Compare against the recorded baseline and also inspect uncommitted changes, since HEAD can remain unchanged while source evolves. After a requested update, rebuild the static site, run its checks, and record the documentation checkpoint and any verification limits.

Existing engine documentation belongs to the Engine Developer space. Keep Game App Developer empty unless the user requests content there. Keep Markdown as the source and generated site output in `docs-site/dist`.

# Project agent rules and skills

Read [.agents/rules/project.md](.agents/rules/project.md) before changing this project. The rules and relevant reusable
skills are indexed in [.agents/README.md](.agents/README.md). For editor code, also
follow [apps/editor/AGENTS.md](apps/editor/AGENTS.md). Load only the skill needed for the current task.

# Temporary build and test files

Check available space before building or testing. Put temporary compiler and frontend output, caches, test projects,
test exports, installer staging, and temporary package copies in a task-owned directory on D:. Prefer focused checks
that fit the available space.

Run other synchronous feature checks with `python -B scripts/feature_build.py run <command>`. The launcher's
`check`, `test_all.py`, and Windows release script already manage their own temporary files. Keep deliverables
outside the temporary workspace. Use `CARGO_TARGET_DIR` only for a cache you intend to manage separately.
After an interruption, `python -B scripts/feature_build.py clean --dry-run` previews unlocked, marked workspaces
at least 24 hours old. Omit `--dry-run` to recover them. The project Codex Stop hook runs the same cleanup.

Before reporting work complete, remove the task's temporary files and verify the directory is gone. Keep only the
requested deliverables and the verification summary. Preserve live projects, original assets, and the installed
Editor and Player. If files are still in use or deletion fails, report exactly what remains and why.

# Project handoffs

For work that spans chats, contributors, or multiple areas of the repo, start
at [Project status](project-status/README.md)
and follow the [coordination rules](.agents/rules/coordination.md). The primary agent owns scope, delegation,
integration,
and the handoff. Read the matching task note before resuming and update it after a material change or a blocker.

When the user is stuck on a feature or structure decision that needs their judgment, offer the
[Grill Me design interview](.agents/skills/grill-me/SKILL.md).
