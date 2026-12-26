---
name: blender-export
description: Export static or skinned Game Engine GLBs from Blender and preserve reimport identity.
---

# Blender export

Check the [engine add-on](../../../integrations/blender/game_engine_export/blender_addon.py) and confirm its operator is registered in Blender. Use Object Mode and Unit Scale 1. Validate selection before invoking an operator with the requested filepath.

- Static meshes and their parent empties use `bpy.ops.export_scene.game_engine_glb`. Exclude animation, constraints, unapplied modifiers and shape keys.
- One root armature and its skinned mesh use `bpy.ops.export_scene.game_engine_character_glb`. Check action assignments and exclude mesh animation and shape keys.

Export outside the managed asset catalog. Preserve source IDs across revisions and save newly assigned IDs in the authorized working copy. Check operator completion and the resulting GLB. For updates use Editor Reimport GLB and verify mesh bindings and character clips when available. Report export and engine verification separately.
