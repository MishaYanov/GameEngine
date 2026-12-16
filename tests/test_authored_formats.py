"""Check the shipped authoring examples and their content-addressed references."""

import hashlib
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCES = ("projects", "examples/starter-projects", "apps/game/assets", "apps/headless/tests/fixtures")
AUTHORED_FILES = ("project.json", "asset-catalog.json", ".clip.json", ".animator.json",
                  ".input-actions.json", ".controls.json", ".ui.json", "cues.json")


def objects(value):
    if isinstance(value, dict):
        yield value
        for child in value.values():
            yield from objects(child)
    elif isinstance(value, list):
        for child in value:
            yield from objects(child)


class AuthoredFormats(unittest.TestCase):
    def test_current_examples(self):
        for folder in SOURCES:
            self.check_examples(ROOT / folder)

    def test_hollow_maze_generator(self):
        generator = ROOT / "projects/the-hollow-maze/tools/build_project.py"
        with tempfile.TemporaryDirectory() as scratch:
            project = Path(scratch) / "maze"
            subprocess.run([sys.executable, "-B", str(generator), "--output", str(project)], check=True)
            self.assertTrue((project / "project.json").is_file())
            self.assertTrue((project / "assets/scenes/maze.json").is_file())
            self.check_examples(project)

    def check_examples(self, root):
        self.assertTrue(root.is_dir(), root)
        for path in root.rglob("*.json"):
            with self.subTest(file=path):
                data = json.loads(path.read_bytes())
                parts = path.relative_to(root).parts
                scene = "scenes" in parts or path.name == "scene.json"
                prefab = "prefabs" in parts or path.name.endswith(".prefab.json")
                if not (scene or prefab or path.name.endswith(AUTHORED_FILES)):
                    # Registered scene and prefab assets can have custom paths.
                    if not isinstance(data, dict) or not ("entities" in data or "base_asset_id" in data):
                        continue
                    scene = "bindings" in data
                    prefab = not scene
                self.check_version(data)
                if path.name.endswith("project.json"):
                    self.assertIn(data["startup_scene_id"], {entry["id"] for entry in data["scenes"]})
                elif scene:
                    self.assertIn("bindings", data)
                    self.assertNotEqual("default_game_camera" in data, "camera" in data)
                    self.check_entities(data)
                elif prefab:
                    self.assertNotEqual("entities" in data, "base_asset_id" in data)
                    if "entities" in data:
                        self.check_entities(data)
                elif path.name.endswith(".clip.json"):
                    keys = [key["id"] for track in data["tracks"] for key in track["track"]["keys"]]
                    self.assertTrue(keys and all(keys))
                    self.assertEqual(len(set(keys)), len(keys))
                elif path.name == "asset-catalog.json":
                    self.check_catalog(path.parent, data)

    def check_version(self, data):
        self.assertIsInstance(data, dict)
        self.assertIs(type(data.get("schema_version")), int)
        self.assertEqual(data["schema_version"], 1)

    def check_entities(self, data):
        for source in [data, *data.get("composition", {}).get("pins", [])]:
            self.assertIsInstance(source.get("entities"), list)
            for entity in source["entities"]:
                self.assertTrue(entity["key"])
                self.assertIsInstance(entity.get("components"), list, entity["key"])
                for component in entity["components"]:
                    self.check_version(component)

    def check_catalog(self, root, catalog):
        root = root.resolve()
        by_id = {row["id"]: row for row in catalog["assets"]}
        self.assertEqual(len(by_id), len(catalog["assets"]), "Duplicate asset ID")
        for row in by_id.values():
            path = (root / row["path"]).resolve()
            self.assertTrue(path.is_relative_to(root), row["path"])
            content = path.read_bytes()
            self.assertEqual(len(content), row["bytes"], row["path"])
            self.assertEqual(hashlib.sha256(content).hexdigest(), row["fingerprint"], row["path"])
        for path in root.rglob("*.json"):
            if path.name == "asset-catalog.json":
                continue
            for obj in objects(json.loads(path.read_bytes())):
                asset = obj.get("source_id", obj.get("asset_id"))
                digest = obj.get("expected_sha256", obj.get("fingerprint"))
                if asset and ("expected_sha256" in obj or "fingerprint" in obj):
                    self.assertEqual(digest, by_id[asset]["fingerprint"], (path.name, asset))
                if "source_id" in obj and "prefab" in obj:
                    self.check_version(obj["prefab"])
                    self.check_entities(obj["prefab"])
