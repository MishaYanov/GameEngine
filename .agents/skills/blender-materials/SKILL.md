---
name: blender-materials
description: Author Blender materials and check Game Engine GLB compatibility.
---

# Blender materials

For engine export, use an opaque Principled BSDF connected to the active Material Output. Use a constant base color or a direct Image Texture on the active UV map. Connect a Non-Color normal image through a tangent-space Normal Map node. Store material slots on mesh data.

Check shared material users before editing. For unsupported procedural graphs, keep the original and bake supported channels on an export copy when authorized. Check UV seams and normal direction under grazing light.
