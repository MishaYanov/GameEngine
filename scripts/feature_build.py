"""Run a feature check with private caches, or recover abandoned build directories.

    python -B scripts/feature_build.py run cargo check --workspace
    python -B scripts/feature_build.py clean --dry-run
"""
import argparse
from contextlib import contextmanager
import os
from pathlib import Path
import re
import secrets
import shutil
import stat
import subprocess
import sys
import time

ROOT = Path(__file__).resolve().parents[1]
STALE_SECONDS = 24 * 60 * 60


def _plain(path, directory=True):
	info = path.lstat()
	kind = stat.S_ISDIR if directory else stat.S_ISREG
	if not kind(info.st_mode) or getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT:
		raise OSError(f"Refusing linked or unexpected build path {path}")


def _workspace_root(create=False):
	# Never follow a relocated target directory, even if its destination is empty.
	path = ROOT
	for part in ("target", "feature-work"):
		path = path / part
		if create:
			path.mkdir(exist_ok=True)
		_plain(path)
	return path


def _lock(file):
	# Also interoperates with build-windows-release.ps1's exclusive FileStream.
	if os.name == "nt":
		import msvcrt
		msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
	else:
		import fcntl
		fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)


def _signature(token):
	return f"game-engine-feature-v1 {token}".encode("ascii")


def _remove(token, owner, dry_run=False):
	"""Delete only a direct child with a matching open, locked ownership file."""
	root = _workspace_root()
	marker = root / (token + ".lock")
	_plain(marker, directory=False)
	if not os.path.samestat(marker.stat(), os.fstat(owner.fileno())):
		raise OSError(f"Build ownership changed for {marker}")
	owner.seek(0)
	signature = _signature(token)
	if owner.read(len(signature) + 1) != signature:
		return False
	run = root / token
	try:
		_plain(run)
	except FileNotFoundError:
		return True
	if run.resolve(strict=True) != run or run.parent != root:
		raise OSError(f"Unexpected build directory {run}")
	# Inspect before deleting anything. Junctions and mounted caches must stay intact.
	def fail(error):
		raise error
	for parent, dirs, files in os.walk(run, onerror=fail):
		for name in dirs:
			_plain(Path(parent) / name)
		for name in files:
			_plain(Path(parent) / name, directory=False)
	if dry_run:
		print(f"Would remove {run}")
	else:
		shutil.rmtree(run)
		if run.exists():
			raise OSError(f"Build directory still exists: {run}")
	return True


def clean(dry_run=False):
	"""Recover interrupted runs. Age alone never authorizes deletion."""
	try:
		root = _workspace_root()
	except FileNotFoundError:
		return
	cutoff = time.time() - STALE_SECONDS
	for marker in root.glob("*.lock"):
		if not re.fullmatch(r"[0-9a-f]{16}\.lock", marker.name):
			continue
		try:
			_plain(marker, directory=False)
			if marker.stat().st_mtime > cutoff:
				continue
			try:
				owner = marker.open("r+b")
			except (BlockingIOError, PermissionError):
				# Another build may still own this directory.
				continue
			with owner:
				try:
					_lock(owner)
				except (BlockingIOError, PermissionError):
					continue
				removed = _remove(marker.stem, owner, dry_run)
			if removed and not dry_run:
				marker.unlink(missing_ok=True)
		except FileNotFoundError:
			continue
		except OSError as error:
			print(f"Cleanup deferred for {marker}: {error}", file=sys.stderr)


@contextmanager
def feature_environment():
	"""One disposable directory per synchronous build. Keep caller-owned Cargo output."""
	root = _workspace_root(create=True)
	token = secrets.token_hex(8)
	run = root / token
	marker = root / (token + ".lock")
	with marker.open("x+b") as owner:
		_lock(owner)
		# Never mark an existing directory as ours, even if a token collides.
		try:
			run.mkdir()
		except OSError:
			owner.close()
			marker.unlink(missing_ok=True)
			raise
		try:
			owner.write(_signature(token))
			owner.flush()
			temp = run / "tmp"
			temp.mkdir()
			env = os.environ.copy()
			env.update(GAME_ENGINE_FEATURE_DIR=str(run), TEMP=str(temp), TMP=str(temp), TMPDIR=str(temp),
				npm_config_cache=str(run / "npm"), NODE_COMPILE_CACHE=str(run / "node"),
				PYTHONDONTWRITEBYTECODE="1")
			if not env.get("CARGO_TARGET_DIR"):
				env["CARGO_TARGET_DIR"] = str(run / "cargo")
			yield env
		finally:
			try:
				if not _remove(token, owner):
					raise OSError("Missing build ownership signature")
				owner.close()
				marker.unlink(missing_ok=True)
				clean()
			except OSError as error:
				print(f"Cleanup deferred for {run}: {error}", file=sys.stderr)


def main(argv=None):
	parser = argparse.ArgumentParser(description=__doc__)
	actions = parser.add_subparsers(dest="action", required=True)
	actions.add_parser("clean").add_argument("--dry-run", action="store_true")
	actions.add_parser("run").add_argument("command", nargs=argparse.REMAINDER)
	args = parser.parse_args(argv)
	if args.action == "clean":
		clean(args.dry_run)
		return 0
	if args.command[:1] == ["--"]:
		args.command.pop(0)
	if not args.command:
		parser.error("run requires a command")
	try:
		with feature_environment() as env:
			return subprocess.run(args.command, env=env).returncode
	except KeyboardInterrupt:
		return 130
	except OSError as error:
		print(error, file=sys.stderr)
		return 1


if __name__ == "__main__":
	sys.exit(main())
