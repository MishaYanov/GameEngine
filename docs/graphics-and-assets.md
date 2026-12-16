# Graphics and asset development

This guide describes the current demo and renderer contracts. See [renderer](crates/renderer/README.md) for prerequisites and [game](apps/game/README.md) for execution and scene modes.

## Asset loading and caches

The asset layer lives in `crates/runtime/src/assets`. `ImageAsset::load` opens/decodes an image, converts it to RGBA8, and flips it vertically once to match the demo UV convention. The manifest enables PNG and JPEG decoding. `ImageAsset::from_rgba8(width, height, pixels)` accepts already decoded data, preserves row order, and rejects zero dimensions, size overflow, or a byte count other than `width * height * 4`. glTF images use this constructor without the standalone-file vertical flip.

`AssetManager::new(root)` canonicalizes an existing directory. Texture lookup joins and canonicalizes the path, rejects resolved paths outside the root, and caches `Arc<VulkanTexture>` by canonical filename. Files must exist; symlinks escaping the root are rejected.

`load_mesh(renderer, id, data)` uploads `MeshData` and caches `Arc<VulkanMesh>` by caller-supplied string ID. Reusing an ID returns the cached mesh even if new data differs. Use distinct stable IDs for distinct geometry. Count and membership methods expose cache state.

`clear()` releases cache references, but materials and other `Arc` holders can keep resources alive. Clearing does not
guarantee immediate GPU destruction. Explicit cache clearing/pruning and scene reconciliation exist; this is not
automatic file hot reload.

## Geometry and shader contracts

The 56-byte `Vertex` at binding 0 contains position, UV, normal, tangent and normal-map UV. Byte
offsets are 0, 12, 20, 32 and 48 at locations 0, 1, 2, 8 and 9 respectively. `InstanceData` adds an
84-byte record at binding 1. Its matrix and tint occupy locations 3–7. Static color draws read
saturation at location 10, byte offset 80. The 112-byte `ModelPushConstants`
contains the model matrix at offset 0, base color at 64, flags at 80 and emissive RGB plus normal-map
scale at 96. Check these offsets in `crates/renderer/tests/unit/vulkan/push_constants.rs`.

| Uniform/resource | Binding                                         |
|------------------|-------------------------------------------------|
| Camera matrix    | Set0/binding0                                   |
| LightingUniform  | Set 0, binding 1, up to 16 directional, point or spot lights |
| Material sampler | Set1/binding0                                   |

Transforms come from local/world scene hierarchy or per-instance batch data. Entity tint combines with source material
color, and normals use inverse transpose with a collapsed-transform fallback. One directional light and one selected
Point or Spot Light can cast shadows. Opted-in meshes use the metallic-roughness material
pass with its texture and factor bindings at set 3.

Rust layout, vertex attributes, descriptor interfaces and both shaders must change together. Shader sources remain
crates/renderer/shaders/triangle.vert and triangle.frag, compiled/embedded during rebuild. Overlay shader attribute
reuse does not imply every draw is a lit scene object.

## Procedural primitives

The working tree extracts shape builders into private modules under `crates/runtime/src/assets/primitives`. Use the public `runtime::assets::MeshData` constructors, rather than importing those implementation modules. These builders create CPU vertex/index data; GPU upload still goes through `AssetManager::load_mesh(&renderer, id, &data)`.

| Constructor | Current geometry and dimensions |
| --- | --- |
| `MeshData::triangle()` | XY triangle at Z=0; three vertices and two opposite-winding index triangles, preserving the existing two-sided geometry |
| `MeshData::cube()` | Unit cube centered at the origin, spanning ±0.5 on each axis; separate face vertices/UVs |
| `MeshData::plane()` | Unit XZ plane at Y=0, spanning ±0.5 in X/Z; four vertices, two triangles facing +Y |
| `MeshData::polygon(sides)` | Regular XY polygon at Z=0 with radius 0.5, center-fan triangulation, facing +Z; requires at least three sides |
| `MeshData::sphere()` | Radius-0.5 rounded mesh centered at the origin, with Y-axis poles |
| `MeshData::capsule()` | Y-aligned capsule with radius 0.5 and cylinder half-height 0.5: total height 2, width/depth 1 |

`polygon(sides)` panics when `sides < 3`; it does not return a validation error. Sphere and capsule currently have fixed resolution: 32 angular segments and eight rings per hemisphere. Their shared `rounded.rs` builder duplicates the UV seam, makes pole positions exact, and skips degenerate pole triangles. Radius, capsule height, and tessellation are not public constructor parameters yet.

```rust
use runtime::assets::MeshData;
let ground = MeshData::plane();
let marker = MeshData::polygon(6);
let ball = MeshData::sphere();
let character_shape = MeshData::capsule();
```

Vertices now include normals. MeshData generates area-weighted normals for missing/zero attributes, with +Z fallback
when no usable sum exists. Split face vertices retain hard edges; imported NORMAL data is checked for finite/nonzero
values and normalized. Tangents, collision shapes, and LOD are not supplied. Each constructor creates fresh CPU data;
use distinct stable upload IDs for different shapes/parameters because an existing cache ID returns the old GPU mesh.

To render, upload the data, pair it with a material in a ModelPart/Model, and spawn a ModelInstance. This does not automatically add primitive entities to the robot demo or give them serialized identifiers. Current scene persistence expects a source `model_path`; procedural meshes have no primitive-specific JSON schema or save/load workflow yet.

The focused primitive test checks cube, plane, polygon(5), sphere, and capsule for finite positions, bounded UVs, and nondegenerate triangles; rounded shapes additionally check outward orientation. A separate should-panic test covers invalid polygon side count. The geometry loop does not include the legacy opposite-winding triangle. Native visual verification of the new shapes has not been performed in this docs review.

## Add a texture or procedural mesh

1. Put a PNG/JPEG under `apps/game/assets` and load it with an asset-root-relative path.
2. Create a material from the texture. Supply `MeshData` and a distinct cache ID to `load_mesh` for new geometry.
3. Put geometry/material parts in a runtime `Model`, spawn a `ModelInstance` in `Scene`, and let `Scene::render_objects()` create borrowed draw requests.
4. Installed starters receive the complete asset tree through recursive copying in `compiler/src/lib.rs`. For generated workspaces, verify admin builder preview includes the asset.
5. Check rendering, texture orientation, depth, resize/minimize, shutdown, and validation logs.

The compiler copies nested game assets, including `props/robot.glb`; keep referenced resources in that tree. Admin source generation still uses an allowlist, so inspect its preview separately.

## GPU lifetime and presentation changes

Keep the instance alive until devices/surfaces are destroyed, and the logical device alive until buffers, textures, descriptors, camera, pipeline, frame, and swapchain resources are destroyed. `ash::Device` clones are handles, not ownership of device lifetime. Release remaining mesh/texture references while the device remains valid.

The game declares scene/cache before `WindowRenderer`, waits for idle before releasing external uploads, and then drops the renderer. The owner groups internal render targets ahead of device/instance/window dependencies and also waits during destruction. Preserve both external and internal lifetime ordering; the types do not enforce every misuse.

Extent/format changes can invalidate depth, pipeline, and frame resources. `WindowRenderer::resize` marks targets dirty; `prepare` waits for idle, takes old targets out, and rebuilds replacements. A zero dimension returns `None`. `draw` exposes `DrawStatus::{Rendered, Suspended, NeedsRedraw}`; the application no longer recreates the swapchain itself.

## glTF and GLB static import

The legacy load_first_mesh API remains distinct from selected static-scene import. The new scene_import path chooses a
glTF default scene or first available scene, visits nodes/parent links, preserves local transforms and selected meshes,
and represents transform-only nodes as nonrenderable scene entities. Shared meshes/materials are reused. SceneData
mesh_index distinguishes source meshes.

Static import rejects unsupported skins/morph behavior and does not provide animation playback. Validation for that
path remains unchanged. A separate `bridge::animation_asset` decoder and `engine_core::animation`
runtime support bounded embedded-GLB skinning through the authored Animation component. Use that component
to keep the original clip, skeleton and skin binding together. [Animation authoring](authoring-objects.md). Geometry/image/resource
budgets, containment checks and graph validation apply. Selected unique meshes have a 256 MiB decoded-geometry preflight
limit including expanded indices. AssetManager caps logical GPU resources at 512 MiB and 8,192 resources, accounting for
externally retained references through a weak-reference ledger. Scene draw expansion is capped at 65,536 render objects
through fallible production APIs. These limits do not measure total driver memory. Full static node/mesh traversal must
not be described as full dynamic glTF support, every material extension, or unrestricted file loading.

Positions/indices, normals, UV and image validation remain part of mesh import. Imported normals are finite/nonzero and
normalized; missing normals use area-weighted generation. Source images support decoded RGB8/RGBA8 and preserve imported
row order. Material overrides are stored per entity and share the original textures.

### Shared material definitions

An [Editor-created material](authoring-objects.md#share-a-material-across-meshes) is a catalogued
`.material.json` asset. A version 1 definition contains a map of typed defaults. For example,
this definition gives static meshes a warm tint and half saturation.

```json
{
  "schema_version": 1,
  "parameters": {
    "base_color": {"type": "color", "value": [1, 0.8, 0.6, 1]},
    "saturation": {"type": "float", "value": 0.5}
  }
}
```

A definition can contain up to 64 parameters within 64 KiB. Each ID starts with a lowercase ASCII
letter and uses up to 32 lowercase letters, digits or underscores. The standard surface multiplies
the resolved `base_color` by the mesh tint, including alpha. All four linear color channels and
the `saturation` float must be within 0 to 1. Their defaults are white and full color.

Other parameters can store finite floats, signed 32-bit integers, booleans, colors, two- to
four-component vectors and texture references. Two additional names control
[local saturation masks](#local-saturation-masks). A texture parameter references a catalogued PNG by UUID. It is validated and
[packaged](compiler/README.md) as a dependency and leaves the imported mesh texture in place.

### Shader graph format

A [visual shader graph](authoring-objects.md#build-a-shader-graph) lives under `shader_graph`
in a version 1 `.material.json` file. Its own version is `2`. A material may omit both program
fields or use one of `shader_graph` and [`effect`](#material-effects). This complete material
uses the same inversion as the starter graph.

```json
{
  "schema_version": 1,
  "parameters": {},
  "shader_graph": {
    "version": 2,
    "nodes": [
      {"id": "base", "position": {"x": 0, "y": 0}, "op": "base"},
      {"id": "invert", "position": {"x": 248, "y": 0}, "op": "invert", "input": "base"}
    ],
    "base_color": "invert"
  }
}
```

Inputs refer to node IDs. Use unique IDs within each canvas, with 1–128 ASCII letters, digits,
underscores, periods or hyphens. Keep both position coordinates within ±1,000,000. Connect
every node to an output without cycles. At least one of `base_color` or `emission` must point
to a color result. The [material effect operations](#material-effects) use the same types.

Each canvas allows 1–17 nodes. A graph can contain up to four subgraphs, each with one `input`
node and a single `output` ID. Only the surface may contain `call` nodes. Each call names a
subgraph and supplies one input. Every subgraph must contribute to a surface output. The
expanded program must fit 16 expressions. Each call expands its body separately, while the
input reuses its caller's register. A single node feeding multiple wires uses one result.

### Material effects

The optional `effect` field of a shared material describes a restricted fragment program.
The fixed shader evaluates a list of typed expressions after surface saturation and before
lighting. It accepts no raw shader code, loops, custom resource bindings or texture sampling
instructions. Paste this object into [Effect source (JSON)](authoring-objects.md#preview-a-material-effect)
to blend from the mesh's current base color to its inverse along the U axis.

```json
{
  "version": 1,
  "expressions": [
    {"op": "base"},
    {"op": "invert", "input": 0},
    {"op": "u"},
    {"op": "mix", "a": 0, "b": 1, "weight": 2}
  ],
  "base_color": 3
}
```

Use 1 to 16 expressions. Each result occupies a register numbered from zero. Inputs must refer
to earlier registers. Connect a color register to `base_color`, `emission` or both. The shader
clamps base RGB to 0–1 and emission to 0–16. An omitted output keeps the incoming value.

| Operations | Inputs and result |
| --- | --- |
| `float`, `color` | A literal `value` containing a number or three linear RGB components. |
| `parameter` | A declared float or color `name`. Colors supply RGB only. |
| `base` | Current surface RGB, including the base texture and tint. |
| `u`, `v`, `world_y`, `normal_y`, `time` | Float inputs from mesh UVs, world height, the interpolated normal or environment seconds wrapped at 4,096. |
| `add`, `multiply` | Registers `a` and `b`. A scalar applies to every component of a color. |
| `mix` | Matching `a` and `b` types and a float `weight` clamped to 0–1. |
| `sine`, `clamp`, `invert`, `fract` | One `input`. Apply sine, clamp to 0–1, subtract from one or take the fractional part per component. |

The engine resolves literals and named parameter registers when binding the material. Their
values must be finite and within ±65,504. Frame inputs such as `time`, UVs, world height,
normal and `base` are evaluated at render time. Animating a standard surface parameter can
change `base` while a `parameter` register with that name keeps its bound value.

### Surface parameters

Use these `float` IDs for defaults and overrides in a [shared material](authoring-objects.md#share-a-material-across-meshes).
A [State Machine](authoring-objects.md#animate-saturation-on-one-object) or [Timeline](editor-workspace.md#reuse-a-timeline)
can animate each independently on a static mesh. An omitted channel starts at its neutral value.

| ID | Range | Neutral | Effect |
| --- | --- | --- | --- |
| `saturation` | 0–1 | 1 | Mixes grayscale and full base color before lighting. |
| `texture_contribution` | 0–1 | 1 | Blends the base texture RGB from white to the sampled color, retaining tint and texture alpha. |
| `normal_strength` | 0–2 | 1 | Scales the normal map on a PBR mesh with valid tangents. Zero disables its contribution. |
| `emission_intensity` | 0–16 | 1 | Multiplies existing emission. Bright highlights can feed HDR bloom. |
| `dissolve` | 0–1 | 0 | Removes coverage using a repeating 128 × 128 pattern in mesh UVs. The shadow pass uses the same pattern. |
| `transparency` | 0–1 | 0 | Scales opacity by one minus the value. At 1 the surface is invisible. |
| `displacement` | 0–2 | 0 | Sets the maximum vertical vertex offset in world units. |
| `reflection` | 0–1 | 0 | Blends the reflected environment into the lit surface according to view angle and roughness. |

Positive transparency moves the surface into the back-to-front blend pass and excludes it from
shadow casting. The renderer sorts by mesh center, so intersecting transparent meshes can show
ordering artifacts. For a gradual cutout with matching shadow holes, leave transparency at zero
and increase dissolve. Meshes with constant UVs sample a single dissolve cell.

### Reflections

Edit a [shared material](authoring-objects.md#share-a-material-across-meshes) and choose **Add reflection**.
Set `reflection` to `0.5`, save the material and apply the component. Move the camera in the lit
view to see the sky reflected on the mesh. The renderer uses the sky gradient when no panorama
is available. A rough PBR surface softens the reflection.

For a local environment, choose **Add reflection probe**. The `reflection_probe` parameter is a
`vector4` containing X, Y and Z half-extents in world units followed by intensity. Each half-extent
must be greater than 0 and at most 100,000. Try `[5, 5, 5, 0.8]`. Inside this box the renderer
projects the sky onto the box around the owner's world origin. Reflective surfaces blend back to
the regular sky over the outer 10% of the box.

For a horizontal mirror, choose **Add planar reflection**. The `planar_reflection` float controls
the contribution of a live mirrored view. Align the mesh surface with the owner's world Y position.
The renderer captures geometry on the camera's side of the plane and excludes the mirror itself.
This single reflection uses half the view dimensions, rounded up and capped at 1,024 pixels per axis.

Probe and planar intensities each range from 0 to 1. A resident scene supports one binding with a
positive probe intensity and one with a positive planar intensity. For a material used on several
meshes, leave both defaults at zero. Use **Override reflection probe** or **Override planar reflection**
on the chosen mesh, then apply the component and save.

### Vertex displacement

Choose **Add displacement** when editing a shared material. Try `0.5` on a subdivided mesh.
The vertex shader adds `displacement × sin(world X) × cos(world Z)` to world Y. The pattern
stays fixed in world space. A coarse mesh can miss peaks because only existing vertices move.
Animate the amplitude with **Set material parameter** in a State Machine or Timeline.

Normals and tangents follow the slope. The shadow pass uses the displaced vertices, and the
renderer expands world bounds vertically by the amplitude in both directions. Collision and
navigation keep their original shape. See [solid surface height](authoring-objects.md#resize-a-solid-surface-during-play)
for a change that affects gameplay.

### Surface saturation

The static mesh shader mixes the linear base color with its luminance. At `0`, each RGB channel receives
`0.2126 × R + 0.7152 × G + 0.0722 × B`. At `1`, the base color passes through unchanged. Intermediate
values interpolate between the two. Tint alone multiplies the texture channels and can leave color visible.

The operation follows texture sampling, tint and any PBR weathering blend. It precedes lighting, fog
and exposure. Colored lights and emission can still color a gray surface. Opacity, shadow coverage,
normal maps and HUD colors stay independent. To compare the result at `0.5`, use a second mesh with
that authored value under the same lighting. The displayed RGB values can differ from an average of
the endpoint screenshots because of tone mapping and display encoding.

Use [a state machine](authoring-objects.md#animate-saturation-on-one-object) to animate a single object
without editing the shared model or duplicating its textures.

### Physically based materials

Open **Inspector → Mesh Renderer → Edit** and enable **PBR material** on a static glTF mesh. Blank metallic and
roughness fields use the factors imported from each primitive. An authored zero is a valid value. The shader keeps
the effective roughness at or above 0.045 to stabilize the highlight calculation. Source alpha masks retain their
cutoff in both the color and shadow passes.

Enable **Weathering layer** to blend a second color, metallic factor, and roughness factor over the base surface.
Import a catalogued PNG up to 1024 × 1024 and 4 MiB for the mask. The linear red channel controls the blend, scaled
by **Mask strength**. Use RGB values in linear space for the weathered color. The mask and glTF surface maps use the
base-color UV set, or set 0 for a material without a base-color texture. Normal maps can use a separate UV set.

PBR samples base color and emission as sRGB. Metallic, roughness, occlusion, and normals use linear textures.
The complete mip chain filters color in linear light and renormalizes averaged normals. PBR uses repeating texture
coordinates and trilinear filtering. The Editor reports unsupported wrap modes and glTF Blend materials when opting
in. Existing material settings keep their original filtering when PBR is off.

To replace an embedded texture shared by several objects, reimport the GLB through **Assets**. The replacement must
support every retained material variant before publication. The renderer shares compatible texture uploads and retains
the previous scene resources until their submitted frames retire. A weathering mask can be imported as another catalog
PNG and selected on the intended meshes.


### Stable mesh references and reimport

A managed model can contain several meshes. New GLB imports assign an identity to each mesh, and **Add to Scene**
keeps those identities when it expands a model's hierarchy. For an existing object, open **Inspector → Mesh Renderer
→ Edit** and choose a mesh by name under **Mesh**. Existing bindings keep their earlier **Mesh index** until you
apply a named selection. To add mesh choices to a previously registered GLB, reimport the original or a compatible
replacement through **Assets**.

A GLB exporter can put a unique name in each glTF mesh's `extras.game_engine_mesh_id`. Keep the value stable across
export revisions, even when the mesh moves within the file or its display name changes.

```json
{"extras": {"game_engine_mesh_id": "tower-roof"}}
```

Reimport preserves a mesh identity when it can prove the match. A legacy numeric binding also needs its physical slot
to stay the same. When a reimport would move a numeric binding, choose the named mesh in the affected Scene or Prop
and save the changes. Reopen the project before retrying if Undo still retains the old binding. Reimport checks saved
Props, linked source versions, inactive scenes and retained edits.

The importer extracts mesh identity in `crates/runtime/src/assets/project_assets/mesh_source.rs`.
See [Performance checks](performance-baseline.md) for ways to measure asset preparation.

### Import or reimport a GLB pack

1. Choose **Assets → Import → Import Static GLB Pack…**. Select 1–16 self-contained static GLBs.
   Import accepts up to 64 MiB per source and 128 MiB for the pack.
2. Choose an existing **Destination folder** under Assets or leave it blank for the root.
   Add a **Name prefix** if needed. **Save Preset** keeps these settings for the project.
3. Choose **Review Pack** and inspect every source and destination. Fix any conflicts and
   review again. Once all files pass, choose **Import Pack**.
4. After updating the external files, use **Assets → Import → Reimport GLB Pack…**. Pick the
   original source paths and choose **Review Reimports**. Each source must match one recorded
   model. For a source shared by multiple models, reimport each model individually.
5. Choose **Reimport Pack**. The source must still resolve to the file reviewed for that asset.
   If a file fails, earlier successes remain in the catalog and later files are skipped.

To recover, keep the results open, correct the source and choose **Review Failed and Skipped**.
Check the destinations, then choose **Reimport Remaining Files**. Successfully updated files keep
their revisions during this retry. If the project or file selection changes, start a fresh review
with just the unfinished files. Verify affected Scene objects and linked Props before export.

### Export static meshes from Blender

From the engine repository, zip the add-on directory with its folder included.

```powershell
New-Item -ItemType Directory -Force .\target | Out-Null
Compress-Archive -LiteralPath .\integrations\blender\game_engine_export -DestinationPath .\target\game-engine-blender.zip
```

1. In Blender Preferences, use **Add-ons → Install…** or **Install from Disk…** in the Extensions menu.
   Select the ZIP and enable **Game Engine Static GLB**.
2. In Object Mode, select the meshes and their parents, including Empty objects. Use a scene Unit Scale of 1.
   Apply all modifiers to a copy of the geometry before exporting.
3. Choose **File → Export → Game Engine (.glb)**. Write the GLB to an export folder outside the project's
   managed asset directory. Save the Blender file after the first successful export to keep its mesh IDs.
4. Use **Assets → Import → Import GLB…** for the first version. When updating an existing asset, select it and use
   **Reimport GLB…**. Scene and Prop references keep their mesh IDs when the exporter supplies the same IDs.

The static profile accepts triangle meshes, transforms, normals, the first UV map, and opaque base color.
Use a supported PNG or JPEG for base-color textures. Apply or remove unsupported modifiers, shape keys,
other material maps, animation, cameras, and lights before using this static path. The exported GLB includes
the profile version and source provenance. The installed Player loads the GLB and its embedded resources.

Keep the add-on in `integrations/blender/game_engine_export`. The fixture generator in
`integrations/blender/build_static_fixture.py` produces two revisions for the managed reimport check.

### Models, instances, and GPU caches

`AssetManager::load_model` resolves a path inside its canonical root and returns a `Model` containing one `ModelPart`
per primitive. Selected-mesh models, static-scene metadata and source resource snapshots are cached separately.
Snapshots retain bounded buffers/encoded images and prepare decoded images only when the selected mesh references
them; a failed preparation leaves the previous snapshot/accounting intact. The source snapshot cache allows four
entries/256 MiB, with 64 MiB resource and decoded-image limits. Image buffers can share immutable storage rather
than copying the same decoded pixels for each material primitive. GPU meshes are cached by canonical path plus
mesh/primitive indices; imported images use canonical path plus image index. Pruning retains sources needed by live
model owners or retained metadata and reconciles accounting. These caches do not detect external file changes or
provide hot reload; project refresh/reload remains explicit.

`load_image_texture` caches decoded image uploads by caller ID. `load_material` uses the imported image or shared `builtin:white` 1×1 texture, enabling factor-only materials. Its `VulkanMaterial` stores factor/sidedness independently even when textures are shared. `loaded_texture_count` includes both file and imported-image caches. Reused IDs keep existing uploads; there is no hot reload/invalidation.

`ModelPart` owns an `Arc<VulkanMesh>` and material; `Model` groups parts. `ModelInstance` owns `Arc<Model>` and independent position/rotation/scale. `Scene` owns instances under increasing entity IDs, with spawn, mutable lookup, removal, and iteration. These types now live in `runtime`; `Scene::render_objects()` handles instance-to-part draw conversion. Requests borrow existing resources, so release them before mutating the scene. Models still hold Vulkan-specific resources, so the API is not backend-independent.

The game loads the robot model once, shares it between two instances, and asks the runtime scene for `RenderObject`
inputs per frame. `clear()` releases cache references; scene/model/material owners can still retain GPU resources.
Release those owners before destroying their device. No complete glTF scene import or ECS is provided by this model
layer. Generic editing now uses SceneEditor above it. Initial JSON scene persistence now records model paths, names,
transforms, and camera via runtime scene_data/scene_io; see [scene persistence](scene-persistence.md).

### Packaging

Compiler and admin source generation include validated asset JSON with supported model/image files, fixing the missing
scene JSON omission. Traversal, entry count, depth, per-file/total bytes and JSON content are checked; links and
unsafe/unsupported files are rejected. Package JSON has a16MiB ceiling even though the scene parser accepts up to32MiB,
so larger valid documents may still require splitting to meet distribution bounds.

Keep external model dependencies under the asset root and inspect source-generation preview. Successful copying or
generation compilation is not an installed-runtime acceptance test.
See [Compiler packaging](compiler/README.md).

## Troubleshooting and manual checks

Check development robot rendering and installed mode separately with its packaged asset tree. Inspect texture orientation, depth ordering, resize, minimize/restore, and clean closure. Debug validation messages use the shared logger. For startup failures, check Vulkan 1.3 driver support and validation layers; for shader failures, check `glslc`; for missing assets, check mode-specific roots and the install copy list.

A native window/GPU is required to validate visual correctness. See [testing](testing.md).

## Bounds, discovery, and visibility

AssetManager computes cached Model bounds from imported CPU positions. Picking uses inverse-transform slab intersections
and a near/far Vulkan camera ray; selection boxes reuse one GPU mesh. The catalog scans sorted GLB/glTF paths with
root/link/depth/entry limits. Repeated panel placements cache and share a template model.

Scene::render_visible uses transformed model AABBs and six Vulkan clip planes, retaining unknown/invalid bounds
conservatively. F7 toggles culling. Draw and triangle totals include enabled selection/gizmo/panel overlays; wall FRAME
and CPU UPDATE averages are not GPU profiling. UI/gizmo geometry is batched into reused host-coherent buffers with fence
completion before updates, reusing the GPU allocation across frames.

## Lights, instancing, and GPU metrics

The Scene and Player use up to 16 directional, Point, or Spot lights. The native adapter combines the scene's
top-level `lights` entries with enabled light components on active objects. A Spot uses the object's local negative Z as its
forward direction. Its inner half-angle gives full cone intensity. The outer half-angle is the end of the falloff.
Choose one enabled Point or Spot under **Scene Information → Scene Lighting → Local shadow caster**. A Spot uses
one 512 × 512 depth map. A Point uses six faces. The selected local light can cast shadows beside the directional light.
[Author scene lights](authoring-objects.md#add-a-point-or-directional-light)

Use **Bake Probe Grid** in **Scene Lighting** to compute a diffuse contribution over a measured area. Set the world
XYZ limits and choose from 2 to 16 samples per axis. Select the new **Diffuse probe grid** and **Apply Lighting** to
bind it to the scene. The bake uses static opaque surfaces and their base-color factors, authored lights, and the
sky or ambient contribution. It estimates one diffuse bounce. Moving or animated props use probe lighting during
rendering without contributing to the bake. Rebuild and apply the grid after changing a bake input. Export verifies
the saved grid's source fingerprint.

**Exposure mode** controls the world image before the HUD. **Manual** applies fixed EV compensation. **Adaptive**
meters the 3D view, clamps the target within the chosen EV interval, and uses independent response times for
brightening and darkening. The exposure resets when entering a new view or play run. After the image settles, an
idle viewport stops waking solely for exposure until the observed scene changes. Legacy rendering is available
and remains the fallback when the required HDR format is unavailable.

### Scene post-processing

1. In **Scene Information → Scene Lighting**, choose **Manual** or **Adaptive** exposure and
   select **Apply Lighting**.
2. Under **Post-processing**, try **Saturation** at `0` with all other fields at their defaults.
   Choose **Apply Post-processing**. Unmasked world pixels become grayscale, including colored
   lights and emission. The HUD retains its colors.
3. Use **Undo** to restore the previous settings or **Save All** to keep the change. To clear the
   profile before switching back to Legacy exposure, choose **Reset Post-processing** and then
   **Apply Post-processing**.

| Control | Range | Default | Effect |
| --- | --- | --- | --- |
| Saturation | 0–2 | 1 | Scales color relative to luminance. |
| Contrast | 0–2 | 1 | Adjusts contrast around 18% gray. |
| Red, Green and Blue tint | 0–2 each | 1 each | Multiplies each channel independently. |
| Vignette | 0–1 | 0 | Darkens the edges of the view. |
| Bloom intensity | 0–2 | 0 | Adds a glow around highlights. Zero skips bloom. |
| Bloom threshold | 0–16 | 1 | Sets the minimum linear luminance for bloom. |

Adaptive exposure meters the original scene. The renderer adds bloom before exposure mapping
and limits its samples to the active viewport. It then applies saturation, contrast, tint and
vignette in that order before display encoding and overlays. Diagnostic views and the Legacy
fallback bypass these effects.

### Local saturation masks

[Add masks to a shared material](authoring-objects.md#keep-selected-surfaces-in-color) to reduce
the effect of scene saturation on selected pixels. A weight of `0` applies the scene value in full.
A weight of `1` uses neutral scene saturation. This preserves the current surface color, including
any earlier [surface saturation](#surface-saturation) changes. Contrast, tint, vignette and bloom
still apply. Masks have no visible effect at scene saturation `1`.

| Parameter | Type | Meaning |
| --- | --- | --- |
| `saturation_mask` | `float` | Weight from 0 to 1 across the bound mesh. |
| `saturation_sphere` | `vector3` | Radius greater than 0 and at most 100,000, inward feather from 0 to the radius, then weight from 0 to 1. |

The sphere follows its active owner's origin, even offscreen. Radius and feather are in world
units. Feather `0` gives a hard edge. The strongest weight at each surface point wins where
masks overlap. A resident scene can have up to eight bindings that declare a sphere, including
repeated uses of the same definition and bindings with zero weight.

### Volumetric fog

In **Scene Information → Scene Lighting**, set **Exposure mode** to **Manual** or **Adaptive** and choose
**Apply Lighting**. Under **Atmospheric Fog**, set **Fog mode** to **Volumetric**, enter the height and distance
controls, then choose **Apply Volumetric Fog**.
Density sets extinction, while scattering intensity sets how much light the medium contributes. Positive
phase anisotropy favors forward scattering, which can emphasize the area around a visible sun direction.
The fog march stops at the opaque depth or the authored end distance. The directional shadow map can interrupt
the scattered light. The HDR composite runs before exposure, so screen-space UI keeps its original colors.

**Low** uses 16 samples and **High** uses 32, both at half the active render width and height. Zero density
skips the volumetric passes. **Use Analytic Fog** removes the volumetric profile and restores the existing
analytic settings. A device that cannot provide the required sampled depth or HDR resources reports its
fallback through the viewport. Water and participating particles receive attenuation at their own fragment depth.

### Environment profiles

In **Scene Information → Environment Profiles**, add a profile with its cycle duration and starting phase in
fixed ticks. Add its member scenes, optional directional sun and precipitation emitter, and ordered keyframes.
Each keyframe can name a cue slot. A member scene can bind that slot to one of its authored sequence instances.
The same profile carries its phase across a scene transition. Pause holds the current phase, and Restart returns
to the starting phase. Streamed cells use their persistent world's profile.

Use **Environment Preview** in the Scene workspace to sample a saved phase, then use **Restore Authored
Environment** to return to the saved scene settings. The preview changes only the viewport. Use Play to observe
committed ticks, emission changes and cues. Save All updates the project manifest after authoring profile changes.

### Environment time

Use a [Timeline cue](editor-workspace.md#reuse-a-timeline) or State Machine action to change the
speed of environmental motion. Enter up to three decimal places from `0` to `1`. At `0.5` the
profile cycle and its cues run at half speed. At `0` they hold their current phase. The active
profile's precipitation emitter follows automatically. Surface weather also samples environment time.

Select **Use environment time** on a Particle Emitter or a single-clip Animation to include it.
Remove any Animator from the object before enabling this for Animation. Other emitters and clips
continue on simulation time. In Play, check that gameplay still responds during a hold and that
setting the speed back to `1` resumes the effect from the held phase.

### Mesh detail and occlusion

Open **Scene Information → Project Mesh Visibility**. Choose a cataloged base mesh and add up to three meshes
with decreasing projected-height cutoffs. Each level uses fewer triangles and should fit inside the base mesh's
local bounds. The renderer uses a 10% threshold band to prevent repeated level switches around one screen size.
Collision, picking and shadow geometry still use the authored base mesh. When a variant is unavailable or the
projection is uncertain, the camera uses full detail.

An explicit occluder uses a self-contained, opaque static GLB with at most 4,096 triangles. Place occluders on
surfaces that close off a view, such as a large stone wall. The camera skips an object only when its projected
bounds are fully behind conservative depth coverage. Openings and uncertain projections keep objects visible.
Set `ENGINE_MESH_LODS=0` or `ENGINE_OCCLUSION=0` before launch to disable either feature for a matched capture.
Consult the viewport visibility report for frustum, full detail, LOD and occlusion counts.

Compatible opaque draws use reusable instance matrix/tint data at binding 1; overlays/unlit/alpha paths
preserve ordering barriers. Buffers can grow up to an explicit limit, so reuse does not mean no allocation during
capacity growth.

GPU timestamps are read asynchronously from a completed range using device period/valid bits and availability, with no
extra query WAIT. Unsupported/not-ready values remain optional. The measured range excludes CPU work, acquisition,
presentation and display pacing. No speedup or utilization claim follows from instancing alone.
See [Performance checks](performance-baseline.md).
