"""Feature workspaces must only reclaim the current build's files."""
from contextlib import redirect_stderr, redirect_stdout
import io
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import time
import unittest
from unittest.mock import patch

from scripts import feature_build as build


class CleanupHookTests(unittest.TestCase):
	def test_stop_hook_resolves_only_engine_checkouts_and_propagates_cleanup_failures(self):
		repo = Path(__file__).resolve().parents[1]
		hook = json.loads((repo / ".codex/hooks.json").read_text())["hooks"]["Stop"][0]["hooks"][0]
		if os.name == "nt":
			command = [shutil.which("pwsh") or "powershell", "-NoProfile", "-Command", hook["commandWindows"]]
		else:
			command = ["sh", "-c", hook["command"]]
		with tempfile.TemporaryDirectory(prefix="hook test ") as temp:
			root = Path(temp).resolve()
			scripts = root / "scripts"
			scripts.mkdir()
			helper = scripts / "feature_build.py"
			helper.write_text("import sys\nassert sys.argv[1:] == ['clean']\nsys.exit(7)\n")
			env = dict(os.environ, GIT_CEILING_DIRECTORIES=str(root.parent))
			for key in ("GAME_ENGINE_HOOK_ROOT", "GIT_DIR", "GIT_WORK_TREE"):
				env.pop(key, None)

			def check(expected):
				result = subprocess.run(command, cwd=scripts, env=env, capture_output=True, timeout=20)
				self.assertEqual(result.returncode, expected, result.stderr)
				self.assertEqual(result.stderr, b"")

			check(0)
			env["GAME_ENGINE_HOOK_ROOT"] = str(root)
			check(7)
			del env["GAME_ENGINE_HOOK_ROOT"]
			subprocess.run(["git", "init", "-q"], cwd=root, env=env, check=True)
			check(0)
			manifest = root / "crates/engine-core/Cargo.toml"
			manifest.parent.mkdir(parents=True)
			manifest.touch()
			check(7)
			env["GAME_ENGINE_HOOK_ROOT"] = str(root)
			helper.write_text("print('cleaned')\n")
			check(0)


class FeatureBuildTests(unittest.TestCase):
	def setUp(self):
		temp = tempfile.TemporaryDirectory(prefix="feature tests ")
		self.addCleanup(temp.cleanup)
		self.root = Path(temp.name).resolve()
		self.work = self.root / "target" / "feature-work"
		self.work.mkdir(parents=True)
		patcher = patch.object(build, "ROOT", self.root)
		patcher.start()
		self.addCleanup(patcher.stop)

	def workspace(self, token, old=True, valid=True):
		run = self.work / token
		run.mkdir()
		(run / "file").write_text("content")
		marker = run.with_suffix(".lock")
		marker.write_bytes(build._signature(token) if valid else b"foreign")
		if old:
			self.age(marker)
		return run

	def age(self, marker):
		past = time.time() - build.STALE_SECONDS - 100
		os.utime(marker, (past, past))

	def test_private_caches_removed_and_output_preserved(self):
		output = self.root / "Editor.exe"
		with patch.dict(os.environ, CARGO_TARGET_DIR=""), build.feature_environment() as env:
			run = Path(env["GAME_ENGINE_FEATURE_DIR"])
			for name in ("TEMP", "TMP", "TMPDIR", "CARGO_TARGET_DIR", "npm_config_cache", "NODE_COMPILE_CACHE"):
				cache = Path(env[name])
				self.assertEqual(cache.parent, run)
				cache.mkdir(exist_ok=True)
				(cache / "data").touch()
			output.touch()
		self.assertTrue(output.exists())
		self.assertEqual(list(self.work.iterdir()), [])

	def test_interrupt_preserves_caller_cache(self):
		cache = self.root / "shared"
		cache.mkdir()
		with patch.dict(os.environ, CARGO_TARGET_DIR=str(cache)), self.assertRaises(KeyboardInterrupt):
			with build.feature_environment() as env:
				Path(env["CARGO_TARGET_DIR"], "keep").touch()
				raise KeyboardInterrupt
		self.assertTrue((cache / "keep").exists())
		self.assertEqual(list(self.work.iterdir()), [])

	def test_failing_command_returns_status_and_reclaims_abandoned_runs(self):
		self.workspace("1" * 16)
		code = "import os,sys; open(os.path.join(os.environ['TMP'], 'test'), 'w').close(); sys.exit(17)"
		self.assertEqual(build.main(["run", sys.executable, "-B", "-c", code]), 17)
		self.assertEqual(list(self.work.iterdir()), [])

	def test_only_old_marked_directories_are_reclaimed(self):
		eligible = self.workspace("a" * 16)
		others = [self.workspace("b" * 16, old=False), self.workspace("c" * 16, valid=False),
			self.workspace("wrong-name"), self.workspace("d" * 16)]
		others[-1].with_suffix(".lock").unlink()
		with redirect_stdout(io.StringIO()) as output:
			build.clean(dry_run=True)
		self.assertEqual(output.getvalue().strip(), f"Would remove {eligible}")
		self.assertTrue(eligible.exists())
		build.clean()
		self.assertFalse(eligible.exists())
		self.assertFalse(eligible.with_suffix(".lock").exists())
		for other in others:
			self.assertTrue((other / "file").exists())

	def test_forced_exit_releases_lock_for_later_cleanup(self):
		code = """
import os, sys
from pathlib import Path
from scripts import feature_build as build
build.ROOT = Path(sys.argv[1])
with build.feature_environment():
    os._exit(42)
"""
		child = subprocess.run([sys.executable, "-B", "-c", code, str(self.root)],
			cwd=Path(__file__).resolve().parents[1])
		self.assertEqual(child.returncode, 42)
		marker, = self.work.glob("*.lock")
		self.age(marker)
		build.clean()
		self.assertEqual(list(self.work.iterdir()), [])

	@unittest.skipUnless(os.name == "nt" and shutil.which("pwsh"), "Windows release tooling")
	def test_windows_release_marker_is_recoverable(self):
		helper = Path(__file__).resolve().parents[1] / "apps/editor-host/release-workspace.ps1"
		env = dict(os.environ, TEST_RELEASE_ROOT=str(self.root), TEST_RELEASE_HELPER=str(helper))
		script = """
$ErrorActionPreference = 'Stop'
. $env:TEST_RELEASE_HELPER
$job = New-ReleaseWorkspace $env:TEST_RELEASE_ROOT
$job.Lock.Dispose()
"""
		subprocess.run(["pwsh", "-NoProfile", "-NonInteractive", "-Command", script], check=True, env=env)
		marker, = self.work.glob("*.lock")
		self.assertTrue(marker.with_suffix("").is_dir())
		self.age(marker)
		build.clean()
		self.assertEqual(list(self.work.iterdir()), [])

	def test_active_lock_prevents_cleanup_regardless_of_age(self):
		with build.feature_environment() as env:
			run = Path(env["GAME_ENGINE_FEATURE_DIR"])
			with patch.object(build, "STALE_SECONDS", -100):
				build.clean()
			self.assertTrue(run.is_dir())
		self.assertEqual(list(self.work.iterdir()), [])

	def test_token_collision_cannot_transfer_ownership(self):
		run = self.workspace("e" * 16)
		run.with_suffix(".lock").unlink()
		with patch.object(build.secrets, "token_hex", return_value=run.name), self.assertRaises(FileExistsError):
			with build.feature_environment():
				self.fail("Unexpected ownership")
		self.assertFalse(run.with_suffix(".lock").exists())
		self.assertTrue((run / "file").exists())

	def link(self, target, path):
		if os.name == "nt":
			import _winapi
			try:
				_winapi.CreateJunction(str(target), str(path))
			except PermissionError:
				self.skipTest("This Windows sandbox forbids creating junctions")
			self.addCleanup(path.rmdir)
		else:
			path.symlink_to(target, target_is_directory=True)
			self.addCleanup(path.unlink)

	def test_nested_redirect_defers_whole_directory(self):
		run = self.workspace("f" * 16)
		outside = self.root / "project"
		outside.mkdir()
		(outside / "keep").touch()
		self.link(outside, run / "redirect")
		with redirect_stderr(io.StringIO()) as errors:
			build.clean()
		self.assertIn("Cleanup deferred", errors.getvalue())
		self.assertTrue((outside / "keep").exists())
		self.assertTrue((run / "file").exists())
		self.assertTrue(run.with_suffix(".lock").exists())

	def test_redirected_workspace_root_is_rejected(self):
		self.work.rmdir()
		other = self.root / "other"
		other.mkdir()
		self.link(other, self.work)
		with self.assertRaises(OSError):
			build.clean()
		with self.assertRaises(OSError):
			with build.feature_environment():
				self.fail("Redirected workspace")
		self.assertEqual(list(other.iterdir()), [])
