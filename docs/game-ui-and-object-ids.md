# Build a game HUD and pause menu

Use the desktop Editor to draw a crosshair during Play, add a pause screen, and show values from a scene object.
Start with an open project and stop Play before editing.
A [playable sample or Blank project](windows-editor-quickstart.md)
works for the crosshair. Controller and health bindings need a project that supplies those values.

## Put a crosshair on screen

1. Open **Game → UI Editor** and choose **New UI Document**. Keep the asset path `game-hud.ui.json`.
2. In **Widgets**, click **Crosshair**. It starts at the center of the canvas. In the Inspector, try **Size**
   `28 × 28` and **Opacity** `0.8`. Leave **Texture** on **Built-in crosshair**, or pick a texture already in Assets.
3. Click **Save UI Document**. Set **Screen** to **HUD**, then choose **Assign to screen**.
4. Click **Save Project** in the UI Editor. Use **Play** to check the crosshair in **Game** view. It follows the
   center of the rendered game area and lets mouse input pass through. Click **Stop** when finished.

**Save UI Document** writes the widget asset. **Save Project** keeps the screen assignment in the project manifest.
You can also save the assignment with **Save All** in the Scene workspace. Use **Document** in the UI Editor to
reopen a saved asset, or open that UI Document from Assets.

## Add a pause screen

1. In the UI Editor, choose **New UI Document** and enter `game-pause.ui.json`. Add a **Label** with **Text** `Paused`
   and set **Offset Y** to `-80` to leave room underneath.
2. Add a **Button**. Set **Text** to `Resume` under **Appearance**, then set **Action** to **Resume** under
   **Bindings**. Optionally add a second Button with **Text** `Restart`, **Action** **Restart**, and **Offset Y** `70`.
3. Choose **Save UI Document**, set **Screen** to **Pause Menu**, and choose **Assign to screen**. Click **Save Project
   **.
4. Start **Play**, focus the **Game** view, and press **Esc**. Choose **Resume** with the mouse, or use **Tab** or the
   arrow keys to focus a button and **Enter** to activate it. Press **Esc** again to resume. With a supported gamepad,
   use **Menu** to open or close the pause screen, **D-pad Up/Down** to move focus, **A** to activate, and **B** to
   resume.

The pause screen takes input while the simulation is paused. **Quit** stops Editor Play or closes the exported Player.
When you're ready to check the standalone version, stop Play, switch to **Scene**, choose **Save All**, and use
**Export Game**. Open `game.exe` from the exported game
folder. [Export walkthrough](windows-editor-quickstart.md#4-export-and-play-the-standalone-game)

## Find a scene object by ID

In **Scene**, select an object and open **Inspector → Object details**. Use **Copy Object ID** to copy its stable
key. Renaming, moving, or reparenting keeps that key. Duplicating creates a separate object with a new key.

To name a role for a scene, enter a **New script ID** such as `main-gate` and click **Add Script ID**. Use up to 64
ASCII letters, digits, underscores, or hyphens, with a unique name within this scene. Save the change with **Save All**.
You can give a different object the same role name in another scene.

An object Script component's reference picker can search by display name, Object ID, and script ID. Choose the
object entry to keep a reference to that exact object. Choose the entry described as **Scene binding** to follow
the current mapping of the role. For example, a script can read a declared `gate` reference with
`ctx.reference_transform("gate")`. Handle the `None` case when writing a script with an optional target.
Required script references are checked by the project build. References resolve in the active scene.

```json
{
  "references": {
    "gate": { "scene_binding": "main-gate" },
    "fixed_gate": { "entity": "castle-gate-lever" }
  }
}
```

The example shows two different declared reference fields. Substitute the ID from **Copy Object ID** for a real
direct reference. The scene stores the Script ID mapping. [Object and component authoring](authoring-objects.md)

## Display controller or health values

Select a widget in the UI Editor and use **Inspector → Bindings**. **Local player** follows the current player
object. **Scene object** selects a specific Object ID. **Scene role** selects a Script ID from the scene.
For the latter two, choose a **Target**. Then choose a **Value**.

| Value                            | Where it comes from                             | Try it with                                                                    |
|----------------------------------|-------------------------------------------------|--------------------------------------------------------------------------------|
| **Grounded**                     | The target's current character-controller state | A Label shows `Grounded` or `In air`.                                          |
| **Speed**                        | The target's planar movement speed              | A Label displays the number to one decimal place.                              |
| **Health (current and maximum)** | Health supplied by the game's progress data     | A Progress Bar uses current divided by maximum. A Label displays both numbers. |

The widget uses authored text, fill, or appearance when the value is unavailable. Change **Preview values** to try
the layout with sample numbers. Check live values in Play with a configured character controller or a gameplay module
that provides health. The UI only reads these values. Gameplay owns damage and healing.

## Add a Rust widget hook

Open **Assets → New Rust Script…**, enter `widget-feedback.rs` as the destination, and paste this example into
**Rust source**. Choose **Apply Asset Operation**. Back in **Game → UI Editor**, select a widget and choose the saved
asset under **Inspector → Scripts → Rust script**. Save the UI Document, then test in Play. Only build projects and
Rust sources you trust. Play and Export compile the source with the authoring machine's local `rustc`, which needs
the `wasm32-unknown-unknown` target. The exported game loads the packaged WebAssembly script and runs it in a sandbox.

```rust
use engine_script_sdk::{Context, Script};

#[derive(Default)]
struct WidgetFeedback;

impl Script for WidgetFeedback {
	fn on_widget_mount(&mut self, ctx: &mut Context<'_>) {
		self.on_widget_binding_changed(ctx);
	}

	fn on_widget_binding_changed(&mut self, ctx: &mut Context<'_>) {
		let low = ctx.number("current_hp").zip(ctx.number("max_hp"))
			.is_some_and(|(current, maximum)| maximum > 0.0 && current / maximum < 0.25);
		ctx.set_widget_opacity(if low { 0.5 } else { 1.0 });
	}

	fn on_widget_activate(&mut self, ctx: &mut Context<'_>) {
		ctx.activate_widget_action();
	}
}

engine_script_sdk::export_script!(WidgetFeedback);
```

On a health-bound Progress Bar this dims the widget below 25% health. On a Button it forwards the button's assigned
action. A scripted Button needs that activation call to run its action. The SDK also offers `on_widget_unmount`,
`set_widget_text`, and `set_widget_visible`. Each widget owns its own script state and can change its own presentation.
Grounded and Speed scripts read `value` with `ctx.boolean` or `ctx.number`, respectively. Widget scripts read from
their binding and do not have the Object Script component's `reference_transform` targets.

Engine implementation starts in `crates/engine-core/src/ui_document.rs`, `crates/runtime/src/game_ui.rs`,
`crates/gameplay-catalog/src/project_scripts/widget.rs`, and `crates/script-sdk/src/lib.rs`.
