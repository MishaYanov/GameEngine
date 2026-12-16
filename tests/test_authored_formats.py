"""Check the shipped authoring examples and their content-addressed references."""

import hashlib
import json
import unittest
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
SOURCES = ("projects", "examples/starter-projects", "apps/game/assets", "apps/headless/tests/fixtures")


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
            for path in (ROOT / folder).rglob("*.json"):
                data = json.loads(path.read_bytes())
                if not isinstance(data, dict):
                    continue
                with self.subTest(file=path.relative_to(ROOT)):
                    if path.name.endswith("project.json"):
                        self.assertEqual(data["schema_version"], 1)
                        self.assertIn(data["startup_scene_id"], {scene["id"] for scene in data["scenes"]})
                    elif "entities" in data or "base_asset_id" in data:
                        self.assertEqual(data["schema_version"], 1)
                        self.assertNotEqual("entities" in data, "base_asset_id" in data)
                        for entity in data.get("entities", []):
                            self.assertTrue(entity["key"])
                            self.assertIsInstance(entity["components"], list)
                        if "scenes" in path.parts or path.name == "scene.json":
                            self.assertIn("bindings", data)
                            self.assertNotEqual("default_game_camera" in data, "camera" in data)
                    elif path.name.endswith((".clip.json", ".input-actions.json", "cues.json")):
                        self.assertEqual(data["schema_version"], 1)
                    if path.name.endswith(".clip.json"):
                        keys = [key["id"] for track in data["tracks"] for key in track["track"]["keys"]]
                        self.assertTrue(all(keys))
                        self.assertEqual(len(set(keys)), len(keys))
                    if path.name == "asset-catalog.json":
                        self.check_catalog(path.parent, data)

    def check_catalog(self, root, catalog):
        by_id = {row["id"]: row for row in catalog["assets"]}
        for row in by_id.values():
            if row["kind"] not in {"prefab", "animation_clip", "animator_graph", "input_actions"}:
                continue
            content = (root / row["path"]).read_bytes()
            self.assertEqual(len(content), row["bytes"], row["path"])
            self.assertEqual(hashlib.sha256(content).hexdigest(), row["fingerprint"], row["path"])
        for path in root.rglob("*.json"):
            if path.name == "asset-catalog.json":
                continue
            for obj in objects(json.loads(path.read_bytes())):
                asset = obj.get("source_id", obj.get("asset_id"))
                digest = obj.get("expected_sha256", obj.get("fingerprint"))
                if asset and digest:
                    self.assertEqual(digest, by_id[asset]["fingerprint"], (path.name, asset))
                if "source_id" in obj and "prefab" in obj:
                    self.assertEqual(obj["prefab"]["schema_version"], 1, path.name)
