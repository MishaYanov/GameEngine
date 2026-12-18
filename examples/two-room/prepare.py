"""Build inputs for a private host set. Run from the engine root in a clean checkout."""
from pathlib import Path
import shutil
import subprocess
from fixture import generate

root = Path("target/two-room-a").resolve()
stage = root / "engine"
stage.mkdir(parents=True)
(root / "tmp").mkdir()
paths = subprocess.check_output([
    "git", "ls-files", "-z", "--", "Cargo.*", "crates", "compiler",
    ".agents/skills/game-development-support/SKILL.md",
    "apps/admin-dashboard/src-tauri", "apps/authoring-agent", "apps/game",
    "apps/headless", "apps/editor-host/src-tauri", "examples/native-game-examples", "examples/starter-projects",
]).decode().split("\0")
for name in filter(None, paths):
    dest = stage / name
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(name, dest)
fixture = stage / "examples/two-room"
generate(fixture / "project")
shutil.copytree(Path(__file__).parent / "src", fixture / "src")
shutil.copyfile(Path(__file__).with_name("Cargo.toml.in"), fixture / "Cargo.toml")

catalog = stage / "crates/gameplay-catalog"
with (catalog / "Cargo.toml").open("a") as manifest:
    manifest.write('\ntwo-room = { path = "../../examples/two-room" }\n')
source = catalog / "src/lib.rs"
code = source.read_text()
anchor = "Some(expedition::ID) =>"
descriptors = "vec![expedition::descriptor()]"
if code.count(anchor) != 1 or code.count(descriptors) != 1:
    raise RuntimeError("Review the gameplay catalog before linking this fixture")
code = code.replace(descriptors, "vec![expedition::descriptor(), two_room::descriptor()]")
source.write_text(code.replace(anchor, "Some(two_room::ID) => Ok(Arc::new(two_room::Factory)),\n\t\t" + anchor))
# Keep the engine's pinned versions. Only the local dependency graph changes.
subprocess.run(["cargo", "metadata", "--offline", "--format-version", "1", "--filter-platform",
                "x86_64-pc-windows-msvc"], cwd=stage, stdout=subprocess.DEVNULL, check=True)
