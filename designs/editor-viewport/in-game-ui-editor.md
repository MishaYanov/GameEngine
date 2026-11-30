# In-game UI editor

Proposed for the Windows Editor and Player. The first working slice is an editable crosshair in both. The first complete
slice adds a health bar and a Retry button driven by project gameplay.

## Authoring workflow

Add **Game → UI Editor** and a **UI Document** asset in Assets. Open a dedicated main **UI** tab. Put the widget palette
and hierarchy on the left, a 2D canvas in the middle, and the Inspector on the right. The Inspector has **Layout**, *
*Appearance**, **Bindings**, and **Scripts** sections. Add, reorder, reparent, duplicate, and select with the keyboard
or mouse. Dragging shows a draft and commits one undoable edit on release. Save and reopen the same asset. Preview
design data in the UI tab and Live Game in Game view.

A designer can select **Add → Crosshair**, see it at the center immediately, and tweak size, tint, opacity, image, or
visibility. The crosshair preset creates an ordinary image widget. Its anchor and pivot are both centered, its offset is
zero, and pointer input passes through it. It aligns to the center of the **rendered game area** at any DPI, including
when the Game view has black bars. The OS cursor, mouse-look, camera aim ray, and eventual aim-assist behavior are
separate systems. Make the preset explicit in the palette and use a project texture or a bundled generic crosshair
image. An authored **HUD** slot replaces the matching legacy game HUD when configured. Existing projects keep the
current HUD until
migrated. [Unity UI systems](https://docs.unity.com/en-us/engine/6000.0/manual/uitoolkits) · [Unity UI Builder](https://docs.unity.com/en-us/engine/6000.6/manual/uitoolkits/uielements/uibuilder/uib-interface-overview) · [Unity anchors and pivot](https://docs.unity.com/en-us/engine/6000.0/script-reference/unityengine/recttransform)

## Data, rendering, and input

- **Document.** A catalogued `.ui.json` stores a versioned tree of stable, document-local widget IDs. Each node has a
  label, layout, kind and properties. The project assigns a document AssetId to a HUD slot. A scene override and
  additional screen slots can use the same mechanism later. Asset references use AssetId. Duplicate regenerates widget
  IDs and remaps references inside the copied subtree. Save or export reports broken references with the document,
  widget, and field.
- **Layout.** Keep authored coordinates in logical units with a reference canvas size. Start with uniform scale, nine
  point-anchor presets, stretch on each axis, offsets, and pivot. Compute clipping, visibility, and stacking from the
  same resolved rectangles used for drawing and hit testing. Accept a game viewport rectangle, DPI and document inputs
  in shared Rust. Cache static layout by document revision, viewport rectangle and scale. Invalidate just the affected
  work when a style or bound value changes. The Angular canvas may use a separate authoring renderer, with fixture tests
  against shared layout values. Native Game view and Player use the same runtime drawing path.
- **Runtime.** Draw HUD in the game content rectangle over the 3D view. Reuse the renderer's screen-geometry APIs. Keep
  UI layout and widget state in shared runtime code, and use one bridge to let Angular call native validation and layout
  for preview. A project can load the same UI document in Editor Play and an exported Player. Draw order, hit order and
  focus order have explicit rules.
- **Input.** HUD decoration passes through by default. Interactive widgets consume only the pointer or
  keyboard/controller input they own. An open modal releases game pointer capture, establishes UI focus and suppresses
  gameplay actions. On close or controller change require a neutral input edge before returning control. Use the same
  game-content coordinate mapping for hit testing as rendering. Test focus loss, lost releases and clicking a disabled
  or obscured
  button. [Unreal UMG guidance](https://dev.epicgames.com/documentation/unreal-engine/umg-best-practices-in-unreal-engine) · [Godot anchors](https://docs.godotengine.org/en/stable/tutorials/ui/size_and_anchors.html)

This is proposed asset data. The image ID is illustrative.

~~~json
{
  "schema_version": 1,
  "reference_size": [1920, 1080],
  "widgets": [
    {
      "id": "crosshair",
      "kind": "image",
      "anchor": [0.5, 0.5],
      "pivot": [0.5, 0.5],
      "offset": [0, 0],
      "size": [20, 20],
      "pointer": "pass_through",
      "image": "5c7bfe38-bc35-42eb-a01f-6e61406d1f1f"
    }
  ]
}
~~~

## Bindings and scripts on widgets

The Inspector lets an author bind a widget property to a named, typed value. **Source** picks the current local player,
an explicit object, or a declared scene binding. **Value** picks a supported field or a project-defined output. *
*Fallback** shows an appropriate state while the source is missing. Preview has sample values for layout work.

- **Locomotion.** The engine publishes a small read-only snapshot, starting with grounded and speed. Add a read-only
  aiming or stance output when a project exposes it. The local-player binding follows possession and rebinds on scene
  change. Changing from keyboard to controller updates prompts through an input-device value while keeping the same
  player source.
- **Health.** The game owns the health pool, damage, healing, invulnerability and defeat. A project script or game
  module publishes a typed health snapshot with current and maximum values together. The engine transports the pair and
  validates finite values. The Progress Bar binds to the pair and clamps the visual fraction. An absent source or
  invalid maximum uses the authored fallback. Initial mount reads the latest committed state, then changes update
  affected bindings. One event can update the bar and text consistently. An unchanged value causes no widget-script
  invocation. Restart resets subscriptions and UI state.
- **Widget scripts.** Add a Rust script asset to a widget in the Inspector. Reuse the sandboxed compiler, fuel limits,
  bounded packets, settings UI and package flow. Start with `on_mount`, `on_binding_changed`, `on_activate`, and
  `on_unmount`. Give scripts named typed bindings and owner-scoped presentation commands such as set opacity and set
  text. Order and validate output against the current widget instance. Apply script output after committed simulation
  state, and queue permitted gameplay intents for the next update. Keep gameplay mutations in gameplay scripts and
  modules. Interactive widgets can emit declared semantic actions such as `retry`. A read binding conveys read access to
  that specific data.

The basic health bar uses a binding directly. A component script is useful when the presentation needs additional logic,
such as flashing red. Proposed SDK example.

~~~rust
fn on_binding_changed(&mut self, ctx: &mut WidgetContext<'_>, field: &str) {
    if field == "health" {
        let low = ctx.number_pair("health").is_some_and(|[hp, max]| {
            max > 0.0 && hp / max < 0.25
        });
        ctx.set_class("critical", low);
    }
}

fn on_activate(&mut self, ctx: &mut WidgetContext<'_>) {
    ctx.emit_action("retry"); // Only if declared for this attachment.
}
~~~

[Unity runtime data sources](https://docs.unity3d.com/6000.0/Documentation/Manual/UIE-runtime-binding-define-data-source.html) · [Unreal event-based UI updates](https://dev.epicgames.com/documentation/unreal-engine/umg-best-practices-in-unreal-engine) · [Object ID design](script-object-identity.md)

## Implementation milestones

Paths below are relative to the engine repository. Files labelled **new** are planned.

| Milestone                                       | Implementation and files                                                                                                                                                                                                                                                                                    | Done when                                                                                                                                                                                           |
|-------------------------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **UI-01 · UI Document and layout**              | Add **new** `crates/engine-core/src/ui_document.rs` for validation and resolved rectangles. Add the asset kind in `crates/engine-core/src/asset_catalog.rs` and a HUD slot in `crates/engine-core/src/project.rs`. Validate ID uniqueness, tree depth, finite geometry and typed fields.                    | Static fixture lays out a centered image and anchored panel consistently at 16:9, 4:3 and ultrawide. Old manifests still open with the HUD slot omitted.                                            |
| **UI-02 · UI tab and authoring**                | Add **new** `apps/editor/src/app/modules/editor/workspace/ui-editor/` and `apps/editor-host/src-tauri/src/commands/editor/ui_document.rs`. Wire existing workspace switcher and asset registration. Build palette, hierarchy, canvas, Inspector, type-safe commands, Save, and undo.                        | Create and open a document from Assets. Move and reparent by mouse or keyboard, including undo/redo. Reopen with the same layout. Escape cancels the current drag.                                  |
| **UI-03 · Crosshair in native Play and Player** | Add **new** `crates/runtime/src/game_ui.rs`. Reuse screen geometry in `crates/renderer/src/ui.rs`. Mount through `apps/game/src/scene_rendering.rs` and `apps/editor-host/src-tauri/src/viewport/windows/draw.rs`. Extend `compiler/src/dependencies/` and `preflight.rs` for document and texture staging. | Edit crosshair size, opacity, position and visibility. Verify center against the actual game rectangle on resize and DPI changes. Confirm mouse-look works through it. Export and run the same HUD. |
| **UI-04 · Text, bars and grouping**             | Extend `ui_document.rs`, `game_ui.rs`, and `ui-editor/` with Panel, Label, Progress Bar, alignment and stack layouts. Define a shared text metrics path and an explicit font asset/default before packaging.                                                                                                | A health HUD scales sensibly with long text, larger text, and narrow windows. Compiler detects a missing texture or font with the widget name.                                                      |
| **UI-05 · Player and locomotion bindings**      | Add **new** `crates/engine-core/src/ui_bindings.rs`. Project committed motion and possession from `crates/engine-core/src/simulation_session.rs`. Build the binding picker and preview data in `ui-editor/`. Use ID-02 for explicit objects and ID-03 only for reusable scene names.                        | Bind a grounded indicator and swap controlled characters. Test the keyboard/gamepad prompt swap, unavailable source and scene restart in both hosts.                                                |
| **UI-06 · Health output and first project HUD** | Add a typed snapshot publication path around `crates/engine-core/src/game_progress.rs` and `ui_bindings.rs`. Add the health publisher and HUD asset under the game project, with a minimal in-repo QA fixture under existing example or test assets.                                                        | Show 100/100 on mount, then 75/100 and 0/100 from gameplay events. Restart restores health. The same authoring workflow works for a different player or game module.                                |
| **UI-07 · Buttons, screens and focus**          | Extend `game_ui.rs`, the native input path in `apps/game/src/main.rs`, and `apps/editor-host/src-tauri/src/viewport_interaction/game_input.rs`. Bind buttons to existing semantic commands. Add a modal stack and navigation order.                                                                         | Open Pause and activate Retry by keyboard, controller, and mouse. The click never attacks or rotates the camera. Escape, focus loss and gamepad reconnect restore ownership predictably.            |
| **UI-08 · Rust scripts on elements**            | Extend `crates/script-sdk/src/lib.rs`, `crates/script-runtime/src/lib.rs`, and `crates/gameplay-catalog/src/project_scripts.rs` with widget hooks. Keep validation and extension metadata in **new** `crates/engine-core/src/ui_scripts.rs`. Add attachment authoring and compiler dependency discovery.    | Attach a health-style script and a Retry action script. Two widget instances have independent state. Invalid commands are diagnosed with the widget ID. Old scene-object scripts still load.        |
| **UI-09 · Release parity and migration**        | Add focused bridge/packaging tests in `compiler/tests/` and Windows acceptance in `apps/editor-e2e/`. Add the authored example HUD to Cinder Oath, and Castle HUD content under its project path. Remove the old aim-quad path in `crates/renderer/src/ui.rs` once the example using it has migrated.       | Verify save/reopen, packaged assets and scripts, screenshot parity, controls, memory stability across repeated opens, and title → Play → damage → Retry/Quit in a copied Windows export.            |

### Implementation evidence

The current Cinder crosshair is assembled in [renderer UI](../../crates/renderer/src/ui.rs) and selected
by [Player scene rendering](../../apps/game/src/scene_rendering.rs). [Editor viewport drawing](../../apps/editor-host/src-tauri/src/viewport/windows/draw.rs)
is the other integration point. Game-space bounds already live
in [GameContentRect](../../crates/runtime/src/game_content_rect.rs).
The [object-script design](conditional-controls-and-object-scripts.md)
and [script asset handoff](../../project-status/tasks/character-rigs-and-script-assets.md) describe existing script
ownership and packaging.
