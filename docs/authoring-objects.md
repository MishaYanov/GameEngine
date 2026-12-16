# Author scene objects and reusable Props

The **Hierarchy** shows the objects placed in the current scene. The **Inspector**
shows the selected object's transform and attached components. The **Assets** drawer
contains reusable project files, including Prop sources and imported models.

## Build a scene

1. Choose **Objects → Cube** or **Hierarchy → Create → Cube**. For a floor, create a
   **Plane**, scale it in the Inspector, and add a **Collider**.
2. Select an object and use **Add Component** for supported features. A mesh gives the
   object its appearance. A collider controls its physical shape. Use Scene roles
   in the Inspector to assign a camera or local player when the object supports it.
3. Create folders in Hierarchy and drag scene roots into them. Folders organize the
   Editor. To give an object a parent transform, use **Make Child Of…** or drag it
   onto a compatible object.
4. Open detailed settings from the attachment card. Animation opens the assigned
   clip. Animator and Controls Graph open their assigned assets. Audio, Behavior,
   and Particle Designer each have a focused authoring view.

Use the arrow keys to move focus in Hierarchy. In the workspace tab list,
use arrows to move focus and Enter or Space to select a tab. The Scene and Game
tabs share the native viewport. [Editor workspace](editor-workspace.md) ·
[Scene editing and commands](scene-editing.md)

## Reuse a group as a Prop

1. Select the objects and choose **Create Prop from Selection…** from Hierarchy.
   Review the pivot and any external references before saving the source.
2. Find the Prop in Assets. **Place Linked Prop…** keeps a link to a specific
   source version. **Place as Copy** makes an independent set of objects.
3. Open the asset in **Prop Workspace** to change its source. It has its own Undo,
   Redo, and Save Prop commands. Use **Show in Assets** to find the active source.
4. For a nested Prop, select the placement in the tree and choose **Open Nested
   Source**. Use the breadcrumb to return to the parent Prop and its placement.
   Use **Review Refresh…** when the parent should use a newer child version.

## Create a Prop variant

A variant is a reusable asset for a recurring change to a base Prop. For example, give a gate a lamp
on one side. The base gate and its other variants stay unchanged. For a change that only belongs to
one scene placement, use [linked placement overrides](#update-a-linked-placement).

1. Select the base Prop in **Assets** and choose **Create Prop Variant…**. Give **Variant path** a
   new name such as `gate-lit.json`, then choose **Create Variant**.
2. Open the variant in **Prop Workspace**. **Inherited** objects come from the base. Edit a name
   or local transform to override it. **Revert Position**, for example, restores the inherited position.
3. Select a parent and choose **Add Child…** to add a local object. **Remove Child** on an inherited
   branch hides that subtree in the variant. Recover it under **Removed children → Restore**.
   Removing a local child deletes its local subtree. Use **Undo Prop** to recover it.
4. Add, edit or remove supported components in the Prop Inspector. **Component overrides** lists
   changes on the selected object. Revert a change or restore a removed component there.
5. Choose **Save Prop**. Reopen the variant after a base edit to check the inherited properties.
   Review existing linked placements separately before adopting the new version.

### Repair a variant after a base edit

If a base edit removes an override target, open the affected variant and read **Resolve variant override**.
Choose a compatible **Replacement target** and **Reassign Override** when available. To drop that change,
choose **Discard This Override**. **Discard Added Subtree** removes the entire local branch whose parent
is missing. Check the result and use **Undo Prop** if needed. Resolve each conflict before **Save Prop**.
If a parent variant is itself broken, repair the parent first.

## Update a linked placement

Select the linked root or a member to inspect its source and overrides. Use
**Review Source Update…** to compare a newer source with the placement's saved
base and local edits. Resolve any conflicts before updating the placement.
**Revert Property** removes one local override. **Unpack** keeps the objects in
the scene and removes their links.

The Editor's **Play** command starts from the selected scene. The standalone
Player starts from the project's startup scene. Save your edits before exporting.
[Project lifecycle](project-lifecycle.md) · [Windows quickstart](windows-editor-quickstart.md)

## Change several objects together

Select several objects in Hierarchy and edit a local transform axis in the Inspector. A field shows
**Mixed** when its selected objects differ. Entering a value sets that axis on the selection.
Use Undo to restore all affected objects together.

Clear **Active in Play** to make the selected object and its descendants inactive when entering Play.
The Inspector identifies an inactive ancestor. To change a linked member's activation, open its Prop source.
You can switch off a whole linked placement at its root.

## Apply Play transforms to the scene

In the Game workspace, open Runtime Inspector and choose **Pause and Review Transforms…**.
Review the local transforms of existing objects and select the changes to keep. Applying them stops Play and
creates one Undo step in the authored scene. Choose **Keep Play Paused** to close the review without adopting changes.

## Connect a door to a frame with a hinge

1. Use two active root objects with enabled solid **Oriented Box** colliders. Keep the frame and door
   separate in the hierarchy. A scene with rigid bodies requires a project simulation rate of at least 30 Hz.
2. Select the frame and open **Game → Scene Information… → Rigid Bodies**. Set **Body type** to **Fixed**
   and choose **Add Rigid Body**. Repeat for the door with **Dynamic**. Add a Fixed body to any floor
   that should participate in the rigid-body simulation.
3. In **Scene Information → Hinges**, select **New Hinge**, then choose the frame for **Body A** and
   the door for **Body B**. Set Body A's local anchor at the pivot and choose **Match Anchors**.
   For an upright door, point the hinge axis up in both bodies' local frames and check that the
   resulting world directions agree.
4. Enable **Limit rotation** and try 0° to 80°. For a powered door, enable the motor, set a 50° target,
   and try stiffness 100, damping 20 and maximum force 1,000. Choose **Add Hinge**. Use **Apply Hinge**
   for later changes.
5. **Save All** writes the body and hinge settings to the project manifest and saves the scene.
   In **Play**, check that the door rotates around its edge and the frame stays fixed.
   Remove a hinge before removing a body it uses.

See [collider choices and solver limits](scene-editing.md#colliders-and-interaction-settings).

## Animate a particle sprite

Open an emitter in **Particle Designer → Rendering**. Choose **Import sprite PNG…** for an RGBA PNG
up to 1,024 × 1,024 pixels and 4 MiB. Import creates a project asset and selects it in the draft.
**Soft transparency** multiplies image alpha by particle opacity. Choose **Cutout** for hard edges.

Enable **Animate sprite sheet** and enter the columns, rows, frame count and frame rate. Frames run
left to right, then top to bottom. For a 6 × 5 grid with a blank final cell, use 29 frames. Preview
the effect, choose **Apply**, then **Save All**. Discarding a draft leaves the imported asset in the
project. Export checks that the image can hold the configured grid.

## Attach a rotation routine

1. Select a mesh object, add a **Script** component and set **Script** to **Rotation Routine**.
2. Use **Routine JSON** to define how the object turns. This example sets its local yaw to 35 degrees on
   start and then turns it at 60 degrees per second.

```json
[{"during":"start","degrees":35},{"during":"fixed_update","degrees":60}]
```

3. Apply the component, then choose **Play**. Stop restores the authored rotation.

The routine runs against the object's local transform. Each entry accepts `during` and `degrees`. Keep
the routine within 256 UTF-8 bytes and six rules. A Character Controller owns its own object's transform.
Play and export validate the routine before running it.

## Create a graph for mesh color

Select a scene mesh and choose **Create Material Graph** in its component settings. Connect the **Color**
node to **Output** for a solid tint. Use **Multiply** and a scalar **Value** to scale the color.
Compile and apply the graph, then Save All. The saved RGB is used in Play and export. Adjust opacity
in the mesh material settings. The graph reports invalid connections before replacing the saved result.
Applying or detaching a graph preserves the mesh's shared material, saturation and PBR settings. The graph swatch shows
the compiled tint. Inspect the textured surface in the native viewport.

## Share a material across meshes

1. Stop Play. Open **Inspector → Mesh Renderer → Edit** on a static mesh. Under **Shared material**,
   choose **New material**. Enter an asset-relative path such as `stone.material.json`. Create any parent folder first.
2. Leave `base_color` white and set `saturation` to `0.25`. Choose **Save material**. This writes
   the shared definition and selects it in the mesh draft. Clear the separate mesh **Saturation**
   field, then choose **Apply Component** and **Save All** to keep the assignment.
3. Edit another static mesh, even in another scene. Choose the same **Material asset** and clear
   **Saturation**. Choose **Override saturation** and enter `1`. Apply and save the component.
4. Use **Edit shared material** to change the default to `0`. The first mesh inherits grayscale.
   The second remains in color until you choose **Reset saturation** and apply the component.

**Reset all overrides** restores all shared defaults for this binding. Switching the selected asset
clears its draft overrides. To edit an independent definition, choose **Duplicate material**, give
it a new path and save it before applying the new assignment. Scene Undo covers the assignment and
overrides. Saving a shared file is a separate operation. If another edit changed the definition,
use **Reload materials** and review the current values before retrying.

To expose another [surface parameter](graphics-and-assets.md#surface-parameters), choose **Edit shared material**
and **Add texture contribution**. Save the material with its default of `1`. On one textured mesh,
choose **Override texture contribution**, enter `0` and apply the component. Its tint remains while
the base texture's RGB contribution disappears. **Reset texture contribution** restores the shared value.

## Build a shader graph

1. Open **Inspector → Mesh Renderer → Edit** on a static mesh. Choose **New material** and
   enter its path. Expand **Material effect** and choose **New shader graph**. The starting
   graph connects **Base texture** through **Invert** to **Base color output**.
2. Choose **UV · U** under **Shader node type** and click **Add shader node**. Repeat for **Mix**.
   The preview keeps the last successful result while new nodes are disconnected.
3. Select **Mix** on the canvas or under **Selected shader node**. Connect **Base texture** to
   **A**, **Invert** to **B** and **UV · U** to **Weight**. Drag from output to input or use the
   selectors below the canvas. Set **Base color output** to the Mix node. The checkerboard now
   blends toward its inverse as U increases.
4. To make a value editable per mesh, add a float or color to the material's parameters.
   Add a **Parameter** node, choose its **Exposed parameter** and wire it into the graph.
   For example, replace **UV · U** with a float weight and remove the unused UV node.
5. Wait for **Effect compiled.** Choose **Save material**, **Apply Component** and **Save All**.
   Check the surface in Play. See [preview limits](#preview-a-material-effect) and
   [graph validation](graphics-and-assets.md#shader-graph-format).

Select a wire and choose **Disconnect wire** to rewire an input. **Remove shader node** clears
its outgoing connections. Use **Undo graph edit** and **Redo graph edit** within the draft.

### Reuse a subgraph

On the **Surface** canvas, **Add subgraph** inserts a call on the base color output, or on
emission when it is the only output. The editor opens the new canvas with **Input** connected
directly to **Subgraph output**. Insert a node such as **Clamp** between them.

Choose **Back to surface**. To use the same operation again, add a **Call subgraph** node,
select the **Subgraph** and connect its input and result. Choose **Open subgraph** or use
**Shader canvas** to edit the shared operation. **Remove subgraph** bypasses every call to it.

### Import a mesh color graph

On a mesh with a saved [Material Graph](#create-a-graph-for-mesh-color), open a new material
and choose **Material effect → Import mesh graph**. This copies the version 1 graph into the
material draft. The original graph continues to set the mesh tint. Check the combined appearance
in Play. A failed import leaves the original and the draft intact.

## Preview a material effect

1. In **Inspector → Mesh Renderer → Edit**, choose **New material** or **Edit shared material**.
   Expand **Material effect**. Choosing **UV blend** or **Invert base** replaces the current JSON effect.
   A material can contain one program. Use **Remove shader graph** to switch to JSON or
   **Remove effect** to start a graph. Use **Duplicate material** first to keep both versions.
2. Edit **Effect source (JSON)** using the [material effect format](graphics-and-assets.md#material-effects).
   Enter **Preview time (seconds)** to sample a time-dependent effect. Wait for **Effect compiled.**
   The register list shows each result type and the parameters used by the program.
3. If a connection is invalid, the last successful preview stays visible. Fix the reported expression
   or choose **Remove effect**. Choose **Save material**, **Apply Component** and **Save All**.
4. Check the actual mesh in Play. The offline preview uses a 48 × 48 checkerboard and the material
   defaults. It omits project textures, mesh overrides, scene lighting, exposure and post-processing.

If an edit introduces a ninth distinct bound effect in a scene, reuse an existing set of parameter
values or remove an override. A rejected shared material replacement leaves the saved file and
catalog unchanged. See [how the runtime counts variants](crates/runtime/README.md#material-effect-variants).

## Keep selected surfaces in color

1. Set [scene post-processing](graphics-and-assets.md#scene-post-processing) to **Saturation** `0`
   with Manual or Adaptive exposure. Start with a colored static mesh and leave its own saturation at `1`.
2. Under **Shared material**, choose **New material** or **Edit shared material**. Select **Add mesh mask**
   and leave **Strength** at `1` to retain color across the mesh. To affect nearby surfaces instead,
   choose **Add sphere mask** on a material without a mesh mask.
3. Try **Radius** `2`, **Inward feather** `0.5` and **Weight** `1`. Surfaces within 1.5 world units
   of the object's origin retain their color. They fade to grayscale over the next half unit.
4. Choose **Save material**, **Apply Component** and **Save All**. To tune one binding, use
   **Override sphere mask** or **Override mesh mask**. Move the sphere owner and check that
   neighboring surfaces regain the scene grade as they leave its [mask](graphics-and-assets.md#local-saturation-masks).

## Animate saturation on one object

To restore color on one of two objects that share a model, place the same textured mesh twice under
neutral light. Give the objects different names so you can distinguish them in the target picker.

1. On each object, open **Inspector → Mesh Renderer → Edit**. Set **Saturation** to `0` and choose
   **Apply Component**. A blank field inherits the bound value or full color (`1`). Use a static mesh without an Animation
   or Animator component.
2. Bind a game action such as `interact` to a key. Give the local player an enabled **Player Controller**
   and a collider. Place a [Sensor collider](scene-editing.md#colliders-and-interaction-settings)
   where the player can reach it. Check that the two collision filters accept one another.
3. Add **Native Behavior** and choose **State Machine**. Under **Sensor inputs**, choose the sensor
   and player as **Actor**, enter `interact` in **Game action ID** and select `activated` as the signal.
4. Define an initial `idle` state and an `active` state. In `idle`, add a **Signal arrives** transition
   for `activated` to `active`. Under **On entry** in `active`, add **Set material parameter**.
   Choose the first mesh as **Target entity** and **Saturation** under **Material parameter**.
   Set **Target saturation** to `1` and enter `2` for
   **Duration (seconds)**. Apply the component and choose **Save All**.
5. Start **Play**, enter the sensor and press the bound key. Only the first mesh gains color.
   **Pause** freezes the transition and **Resume** continues it. **Stop** restores the saved
   appearance of both objects without adding a gameplay operation to Undo.

The Editor rounds a positive duration to the nearest simulation tick with a minimum of one tick.
Two seconds at 60 Hz saves 120 ticks. Zero applies the value immediately. For the shading order and
the effect of colored lights, see [surface saturation](graphics-and-assets.md#surface-saturation).

To fade another parameter at the same time, add a second entry action on the same mesh.
For example, select **Dissolve** and set **Target dissolve** to `1` over four seconds. The color
transition finishes halfway through the dissolve. Each parameter keeps its own end time.

For a scripted transition, attach a project Rust script to the mesh. This Script SDK example restores
the owner's color over 120 simulation ticks when the script starts.

```rust
use engine_script_sdk::{Context, Script};

#[derive(Default)]
struct RestoreColor;

impl Script for RestoreColor {
    fn on_start(&mut self, context: &mut Context<'_>) {
        context.set_saturation(1.0, 120);
    }
}

engine_script_sdk::export_script!(RestoreColor);
```

The script can target only its own static mesh through this command. Use a State Machine for another
entity or a [Timeline](editor-workspace.md#reuse-a-timeline) for a cue with a scene-specific role.

## Change a light during Play

1. Add a Light to an active object. The Light component can start disabled.
2. In a State Machine state's **On entry** list, choose **Set light**. Pick the object under
   **Target entity** and select **Light enabled**.
3. For green light, enter `6` for **Light intensity** and `0`, `1`, `0` for **Linear red**,
   **Linear green** and **Linear blue**. Apply the component, save and enter the state in Play.

Intensity ranges from 0 to 1,000,000. Each linear RGB channel ranges from 0 to 1. The action
preserves the light's position, direction, kind, range and cone. To turn the light off, clear
**Light enabled** in a second state's action. Turning the selected local shadow caster back on
restores its shadow selection. A [planar reflection](graphics-and-assets.md#reflections) can
show the changed lighting on nearby geometry.

## Resize a solid surface during Play

1. Start with an active static mesh at the root of the Hierarchy. Align a solid **Box** collider
   with its base, enable collision, set rotation to zero and keep all scale components positive.
2. In a State Machine state's **On entry** list, choose **Set surface height**. Select the mesh
   under **Target entity** and enter `2` for **Surface height (world units)**. Apply and save.
3. Enter that state during Play. The collider becomes two world units tall. Its lower face stays
   fixed and the mesh resizes with it. Check the new top with the player or a navigation follower.

The allowed total height is `0.001` to `10000`. Sensors, bound rigid bodies and objects with
character or player controllers are ineligible. Keep dependent colliders, controllers, terrain
and water out of the object's subtree. If the surface supports navigation, check the
[floor and clearance requirements](crates/runtime/README.md#surface-height-changes).
For a visual wave that leaves the collider in place, use
[Displacement](graphics-and-assets.md#vertex-displacement).

## Remove an inherited object from one Prop placement

Select an inherited leaf in a linked placement and choose **Remove Object from This Instance** under
**Linked Prop**. Resolve that object's local property overrides first. Choose the linked root to
find the presence override and **Restore Object**. When an incoming source adds children to a
removed object, use **Use Source** to keep that updated branch.

## Add a point or directional light

1. Choose **Objects → Point Light** or **Objects → Directional Light**. You can also create one inside a
   folder from its Hierarchy **Create** menu. The Editor selects the new object.
2. Use the selected object's **Transform** to place a Point Light or aim a Directional Light. A Point Light
   follows the object's world position. A Directional Light shines along the object's local negative Z axis
   after applying its parent transforms. **Objects → Spot Light** creates a cone aimed along the same axis.
3. In **Inspector → Light → Edit**, set the type, linear RGB color and intensity. **Range (metres)** controls
   a Point or Spot Light's reach. A Spot Light's **Inner half-angle (degrees)** and **Outer half-angle (degrees)**
   set the cone and its falloff. You can also attach **Light** to an existing object through **Add Component**.
   Choose **Apply Component** and **Save All**.

Light settings are saved with the object. This example is a Point Light component that fits inside a scene
object's `components` list.

```json
{
  "id": "light",
  "schema_version": 1,
  "enabled": true,
  "data": {
    "kind": "light",
    "settings": {"kind": "point", "color": [1.0, 0.75, 0.5], "intensity": 1.5, "range": 8.0}
  }
}
```

A [schema-1 scene](scene-persistence.md#scene-schema-and-persistent-identity) can also have a top-level
`lights` list. When the scene has room for those objects, the Editor maps each entry to a Light component
with its original object key. Opening the scene leaves the file unchanged. Saving writes the component and
object transform together. The renderer accepts up to 16 lights per scene.

See `crates/engine-core/src/components/light.rs` for the component, `crates/engine-core/src/scene_data/lights.rs`
for the mapping and `crates/runtime/src/scene/render.rs` for the world-space pose.

## Drive a Character Controller with root motion

On an object with an enabled **Character Controller**, open its **Animator** binding and select a compatible
imported rig. Set **Root motion source node** to the GLB index of the rig ancestor that contains the clip's
planar translation. Apply the binding, then test the clip against an obstacle in Play.

The Animator supplies planar displacement to the motor each fixed step. The motor resolves collisions,
and the visual pose stays aligned with the accepted position. The motor continues to own jumping and gravity.
Clear the source node to let the usual movement input drive planar motion.
