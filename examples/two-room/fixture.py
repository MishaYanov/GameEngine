"""Generate a standalone project using only the engine's cube primitive."""
import json
import shutil
from pathlib import Path


def entity(key, position, color=None, scale=(1, 1, 1), collider=None):
    components = []
    if color:
        components.append(dict(id="mesh", schema_version=1, enabled=True, data=dict(
            kind="mesh_renderer", model_path="models/cube.glb", material=dict(base_color_factor=color))))
    if collider:
        shape = dict(kind="box", offset=[0, 0, 0], half_extents=collider)
        if key == "arrival":
            shape["interaction"] = dict(sensor=True)
        components.append(dict(id="shape", schema_version=1, enabled=True,
                               data=dict(kind="collider", collider=shape)))
    return dict(key=key, name=key, active=True, components=components,
                transform=dict(position=position, rotation=[0, 0, 0], scale=scale))


def generate(root: Path):
    assets = root / "assets"
    (assets / "models").mkdir(parents=True)
    (assets / "scenes").mkdir()
    shutil.copyfile("apps/editor-host/src-tauri/assets/primitives/cube.glb", assets / "models/cube.glb")
    scenes = []
    for room in ("studio", "hall"):
        objects = [
            entity("floor", [0, -.1, 0], [.18, .2, .26, 1], [10, .2, 7]),
            entity("actor", [0, .5, 2], [.92, .67, .18, 1], [.6, 1, .6], [.5, .5, .5]),
            entity("arrival", [0, .5, 2], collider=[1, 1, 1]),
        ]
        if room == "studio":
            objects.extend([
                entity("bucket", [-1.6, .5, 0], [.03, .38, .95, 1]),
                entity("seal", [1.6, 1, 0], [.5, .5, .5, 1], [1.6, 2, .4]),
            ])
        else:
            objects.append(entity("column", [0, 1.5, 0], [.38, .1, .55, 1], [1, 3, 1]))
        bindings = {"paint_azure": "bucket"} if room == "studio" else {}
        scene = dict(schema_version=1, lights=[], bindings=bindings, entities=objects,
                     camera=dict(position=[0, 4, 9], pitch=-.35, yaw=0, vertical_fov=.86, near=.1, far=55),
                     environment=dict(ambient_linear=[.8, .8, .8]))
        path = f"scenes/{room}.json"
        scenes.append(dict(id=room, asset_path=path))
        (assets / path).write_text(json.dumps(scene, indent=2))

    project = dict(schema_version=1, name="Paint Rooms", fixed_hz=60, max_catchup_steps=8,
                   gameplay_module="two_room", startup_scene_id="studio", scenes=scenes, behaviors=[],
                   input_profile=dict(schema_version=1,
                                      movement=dict(negative_x="arrow_left", positive_x="arrow_right",
                                                    negative_y="arrow_down", positive_y="arrow_up"),
                                      actions=[dict(id="interact", key="w"), dict(id="apply", key="s")]))
    (root / "project.json").write_text(json.dumps(project, indent=2))
