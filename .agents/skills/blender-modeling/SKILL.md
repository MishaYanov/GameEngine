---
name: blender-modeling
description: Build and assemble static props and modular meshes in Blender.
---

# Blender modeling

Establish dimensions, pivot and snap spacing from the target scene. Compare evaluated world bounds after parenting. Test a modular piece by placing a linked copy against its neighbor and checking seams from the intended camera. Remove temporary test copies.

For engine static meshes, keep editable modifiers on the source. Apply them on an export copy when necessary. Inspect face orientation after mirroring and preserve parent empties needed for placement.
