# Project gameplay SDK

Write a game’s rules in Rust, try changes in Editor Play and ship them with the standard Player.

A project has one game-wide module. Keep shared state, objectives and rules that affect several objects
in this module. You can still attach object scripts to individual entities. Each game exports its own
WebAssembly file and uses the same Editor and Player binaries.

## Start a project

On your development machine, install a Rust toolchain that supports the 2024 edition. Make sure the
Editor can find `rustc` on its PATH. If you use rustup, run these commands before starting the Editor.

```powershell
rustc --version
rustup target add wasm32-unknown-unknown
```

Compile only trusted projects. The Rust compiler can read files on the author’s computer while building.
The exported game runs the compiled module without Rust installed.

1. Choose **File → New Project…**. Under **Start with**, choose **Gameplay · Counter**. Give the
   project a name and a new destination. The wizard creates `assets/gameplay/main.rs`.
2. Select **Play**. In Game view, watch `seconds` increase in **Runtime Inspector**. The starter
   counts simulation steps using the project’s fixed rate. The HUD shows the score.
3. Select **Stop** and play again. The counter starts fresh. Choose **Gameplay · Blank** instead
   for a minimal update hook that displays **Ready**.

To add rules to an existing project, stop Play, finish drafts and use **Save All**. Choose
**Game → Project Gameplay…**. Start with a project that has no gameplay module, gameplay settings
or `assets/gameplay` directory. Select **Blank** or **Counter** and click **Create Module**.
Adding the module reopens the startup scene and clears the undo and redo history.

The Editor package includes `release/gameplay/templates/blank.rs` and
`release/gameplay/templates/counter.rs`. To reuse a template manually, copy one of those files to
`assets/gameplay/main.rs` in a new project and set `"gameplay_module": "project"` in `project.json`.
Keep existing scenes, input and other project fields. Use UTF-8 source files. You can split code into
sibling files such as `rules.rs` and reference them with `mod rules;`. The Editor supplies
`engine_script_sdk` and compiles directly with `rustc`. This workflow supports up to 64 Rust files
in the same directory, each at most 64 KiB, without a Cargo dependency graph.

## Edit rules during Play

Try this complete `main.rs` in a blank gameplay project. It awards one point every 60 fixed steps
without any input bindings or scene objects.

```rust
use engine_script_sdk::{Game, Gameplay, export_gameplay};

struct Timer;

impl Gameplay for Timer {
    fn update(game: &mut Game<'_>) -> Result<(), String> {
        let ticks = game.get("ticks").saturating_add(1);
        if ticks >= 60 {
            game.set("ticks", 0);
            game.set("points", game.get("points").saturating_add(1));
        } else {
            game.set("ticks", ticks);
        }
        game.hud("Timer", "Points earned", game.get("points"), false);
        Ok(())
    }
}

export_gameplay!(Timer);
```

To test hot reload, change `saturating_add(1)` **on the points line** to `saturating_add(2)`
during Play and save the file in your code editor. Watch **Reloads** in **Runtime Inspector**.
Once it increases, `points` should advance by two from its existing value. The inspector shows committed integer keys
and values. Local Rust variables such as `ticks` appear there only if you write them with `set`.

The Editor watches `main.rs` and its Rust siblings in `assets/gameplay`. It compiles changes
in the background. Object and widget scripts outside this directory have a separate workflow.
Resume Play if paused so the next simulation step can test the new rules. The Editor checks
`enter` without changing the running scene. Its effects apply the next time a scene loads.
A successful reload keeps the current world and progress.

If compilation or the first hook fails, check the diagnostic in **Runtime Inspector**. The previous
rules remain active. The engine can also pause Play if it rejects an action batch. Correct the
source, save again and resume if needed. Fix errors before exporting, since the build uses your
saved files.

Stop Play and reopen the project after editing its manifest or input profile externally. Recording,
replay and the standalone Player use fixed code for the run.

## Connect input and objects

In **Game Builder → Input Maps**, add a named action and bind a key. For project bindings, use
**Apply Bindings**, then **Save All**. Use the exact action ID in the gameplay settings.
For scene objects, use stable entity keys. A display name can change independently.

The following fields belong at the top level of `project.json`. Merge them with your existing
project. This example assumes the action `activate` exists and the scene contains a mesh with key
`indicator`. Omit both save fields if you do not need disk checkpoints.

```json
{
  "gameplay_module": "project",
  "gameplay_settings": {
    "actions": ["activate"],
    "objects": ["indicator"],
    "save_id": "example.switch",
    "save_version": 1
  }
}
```

With those settings, replace `main.rs` with this example. Each press toggles an indicator and
requests a checkpoint. The entry hook restores the indicator as soon as the scene loads.

```rust
use engine_script_sdk::{Game, Gameplay, export_gameplay};

struct Switch;

fn display(game: &mut Game<'_>) {
    let color = if game.get("on") == 1 {
        [0.0, 0.8, 0.4, 1.0]
    } else {
        [0.2, 0.2, 0.2, 1.0]
    };
    game.tint("indicator", color);
}

impl Gameplay for Switch {
    fn enter(game: &mut Game<'_>) -> Result<(), String> {
        display(game);
        Ok(())
    }

    fn update(game: &mut Game<'_>) -> Result<(), String> {
        if game.pressed("activate") {
            game.set("on", i32::from(game.get("on") == 0));
            display(game);
            game.save();
        }
        game.hud("Switch", "Activate to toggle", game.get("on"), false);
        Ok(())
    }
}

export_gameplay!(Switch);
```

If only one scene contains the indicator, guard both `display` calls and the interaction with
`game.scene() == "your_scene_id"`. A command targeting a missing or undeclared entity rejects
the batch. That protects the previous state, HUD, checkpoint and other objects from a partial update.

## Game API

Implement `Gameplay` on a stateless type and export it once using `export_gameplay!`.
The optional `enter` hook runs before a scene becomes active. It can change tint, visibility,
local position and light properties. Return `Ok(())` to accept a hook or `Err("message".into())`
to reject it. The engine calls `update` once per fixed simulation step.

| Call | Use |
| --- | --- |
| `scene()`, `step_seconds()` | Read the current scene ID and fixed step duration. Duration is zero during entry. |
| `pressed(id)`, `held(id)` | Read the press edge or current held state for a declared action. |
| `entered(sensor, actor)`, `exited(sensor, actor)` | Test a sensor boundary crossing by object keys. |
| `local_position(key)`, `color(key)` | Read the initial local position or material override color for this call. Missing data returns `None`. |
| `get(key)`, `set(key, value)` | Read or write a signed 32-bit integer. An unset key reads as zero. A write is visible to later reads in this call. |
| `tint(key, rgba)`, `visible(key, bool)` | Replace the material override with an RGBA tint in the range 0 to 1, or change visibility. |
| `position(key, xyz)`, `light(key, enabled, intensity, rgb)` | Set a local position or update a light. Use three-element float arrays for XYZ and RGB. |
| `animate(key, parameter, bool)`, `collision(key, bool)` | Set an animator Boolean or enable or disable collision. |
| `travel(scene_id)` | Request one registered scene change. Run values survive the transition. |
| `hud(objective, detail, score, completed)` | Publish a nonempty objective, optional detail string, integer score and completion flag. Each text field allows 128 UTF-8 bytes. |
| `save()` | Request a Player checkpoint of the current scene and committed values. Call once on a separate step from travel. |

The settings accept up to 32 distinct actions and 1,024 distinct gameplay object keys.
These keys identify objects exposed to the game script. The scene can contain other objects too.
Keep up to 128 integer values and issue up to 1,024 gameplay commands per call, including
`set`, `hud` and `save`. A progress transaction still allows at most 64 changes.
Use 1–64 ASCII letters,
digits, periods, underscores or hyphens for value keys, declared action IDs and the save ID.
Object keys follow the scene format and can use up to 256 bytes here.

To display a number in a custom HUD, select a label in the UI editor. Under **Bindings**, set
**Source** to **Gameplay value** and **Gameplay key** to a value such as `points`. The label uses
its authored fallback until the game first writes that key.

## Export and test a checkpoint

1. Stop Play and select **Save All**. Select **Export Game…** and choose a separate destination.
   The export builds `assets/gameplay/main.wasm` and leaves the gameplay Rust source in the authoring
   project. Distribute the whole exported game folder.
2. Launch the exported `game.exe`. The Player opens the project’s startup scene on a fresh run.
   With the switch example, press the bound key once. Check that the indicator changes color
   and the score reads 1.
3. Close the game and launch it again using the same operating system account. The saved scene and
   values should return. The entry hook reconstructs the tint. Editor Play, smoke tests and portable
   playtests leave the Player’s save slot untouched.

The Player identifies a slot by project name and `save_id`. Choose a stable, unique ID for each
game. Set a positive `save_version`. A checkpoint stores the scene ID and game values. Derive world
changes from those values on entry and refresh the HUD during updates. **F10** restarts the run.
The previous disk checkpoint remains until the game saves again.

If the Player reports **Save unavailable**, it keeps progress temporary and protects the existing
file. Check the version, saved scene and value keys. There is no automatic migration. Choose a new
save ID for a deliberately separate slot. If a write fails, the Player reports the failure and retries.

### Verify a save across two playtest runs

For an automated check, use the installed Player from the exported game folder. Configure a save slot
and provide absolute paths to two compatible playtest files. The first trace must trigger `game.save()`.
The second must start in the saved scene and expect the restored values.

```powershell
.\game.exe --replay-playtest "D:\Playtests\save.json" --playtest-checkpoints
.\game.exe --replay-playtest "D:\Playtests\resume.json" --playtest-checkpoints
```

Wait for the first process to exit before launching the second. Keep the same user profile, project
name, `save_id` and `save_version`. This option reads and writes a separate `PlaytestCheckpoints`
folder and protects ordinary Player saves. For a fresh replay, omit `--playtest-checkpoints`.
An ordinary replay ignores both save locations and leaves the test checkpoint available for later runs.
