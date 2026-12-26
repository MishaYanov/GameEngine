---
name: blender-director
description: Coordinate Blender MCP work across disciplines or match a visual reference for a Game Engine asset.
license: MIT
---

# Blender director

Identify the asset's intended viewing distance, scale, platform and deliverable. Use project budgets when known.
For a reference match, align the camera and compare the blockout silhouette and proportions before adding detail.

Discover tools from the connected Blender MCP server. Check the active file, scene and selection with
`get_addon_status` and `get_scene_info` when available. Keep one writer per live scene. Use scoped
`execute_blender_code` calls for local edits and inspect state before retrying a timed-out operation.
Keep external services and paid generation opt-in.

Load only the skills needed for the requested result.

- [Modeling](../blender-modeling/SKILL.md) for shapes, dimensions and assembly.
- [Materials](../blender-materials/SKILL.md) for surface and texture compatibility.
- [Animation](../blender-animation/SKILL.md) for deformation and clip preparation.
- [Lighting](../blender-lighting/SKILL.md) for camera and light evaluation.
- [Export](../blender-export/SKILL.md) for static or character GLB delivery.

Use `look` to compare the result with the intended view. Check corrected areas again and report any
remaining visual differences. Distinguish Blender previews from tested engine imports.

Adapted from [arjun988/blender-skills at 7b6c2b1](https://github.com/arjun988/blender-skills/blob/7b6c2b12b00c9774d4e504f785db32ce9761f250/.claude/skills/blender-director/SKILL.md)
under the [MIT license](LICENSE).
