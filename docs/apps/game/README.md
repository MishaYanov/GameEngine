# Standalone game runtime

Source: `apps/game`. The source executable defaults to Development mode with the native learning tools.
Installed projects default to Player mode. The Development tools and the Angular/Tauri editor use shared core
behavior and scene semantics.

## Run

From the repository root, launch an editable [Crossroads project](../../windows-editor-quickstart.md#play-crossroads)
in Player mode. Substitute the path to your saved project. [Setup](../../usage.md)

```powershell
cargo run --locked --offline -p game -- --player --project 'D:\Projects\Crossroads\project.json'
```

To launch the bundled Cinder Oath sample instead, enable the examples feature. This selects
`projects/cinder-oath/project.json` by default.

```powershell
cargo run --locked --offline -p game --features native-examples -- --player
```

An installed Player opens the `project.json`
beside the executable. Keep that manifest and its ``assets`` directory together. Development builds need
Vulkan 1.3 and the Vulkan shader compiler.

## Runtime foundations

The Player resolves object hierarchy, model and material assets, and lighting from the saved project. It advances
gameplay with bounded fixed steps. Runtime synchronizes the accepted state with the renderer and updates the
window, native input and audio. [Scene, simulation and rendering pipeline](../../pipeline.md).

### Open an authored project

Use **File → Open Project…** in the Editor to open a project manifest. The standalone Player opens the manifest
in its own package. Export a project from the Editor or use the compiler's `--export` command.
For development checks, open the Primitive Workshop or Conditional Authoring fixture under
`apps/headless/tests/fixtures`. Use the [headless runner](../../testing.md#headless-replay) to exercise
the same simulation paths from an automated replay.

## Modes and authored gameplay

For a source launch, use `--development` or `--player` with the project argument above. Installed project
detection selects Player by default; the older environment switch remains a compatibility input. Development retains
existing controls, but native SceneEditor delegates edits/history to core EditorSession.

Project schema 3 identifies `startup_scene_id` in its scene catalog. The player loads that document and applies its
scene-scoped ControlledMove/Spin behaviors, including shared settings, through the same SimulationSession used by
editor Play. Both paths resolve the manifest's optional `gameplay_module` through `gameplay-catalog` when Play
starts. An omitted selector uses configured behaviors. GameSession owns the current simulation and explicit
replacement boundary. RobotGame and older
CommandHistory APIs remain compatibility helpers, not the normal GameApp behavior pipeline.
See [project lifecycle](../../project-lifecycle.md), [workspace architecture](../../architecture.md)
and [runtime](../../crates/runtime/README.md).

Keep the manifest, scenes, models and asset dependencies together in an installed project.

## Save and resume an Expedition

Export [Crossroads](../../windows-editor-quickstart.md#play-crossroads) or a project with
[Expedition](../../editor-workspace.md#configure-an-expedition) enabled. In the standalone Player,
meeting the keeper, collecting supplies, resting at camp and completing the quest set checkpoints.
Watch the HUD for confirmation. **F5** saves your current position and progress to the same slot.
After launching the same game again, press **F9** to resume. **F10** starts a fresh run.
The next save or checkpoint replaces the previous one.

On Windows, saves live under `%LOCALAPPDATA%\GameEngine\Expedition`. The Player selects a slot
from the project configuration and the exact startup scene file at the start of each run. All saves
in that run use the same slot.

If the startup scene changes on disk during play, the Player blocks **F9** and any return to the
changed scene. Restart the game to use the new scene. The new version has its own slot. If you see
**No compatible save**, launch the build that created the save. The Player validates progress
before loading it.

Use the startup scene for these shortcuts. Gameplay bindings for F5 or F9 take priority.
Editor Play, recordings, replay and smoke tests leave local game saves alone.
**Save All** in the Editor saves authored changes separately.

## Player scene switching

Scenes can switch through [authored routes](../../editor-workspace.md#connect-scenes-with-scene-flow) or by request
from the selected gameplay module. Cinder Oath uses its module to move from the introduction into the vault when
the introduction finishes or the player skips it.

For an authored route, the Player reads and parses the catalog destination on a bounded worker. A route can start
this preparation near a sensor or when a Timeline starts. After activation, the Player can show a waiting frame
while it polls for a completed read. While the route is pending, press **F7** to cancel. After a failure, press
**F8** to retry from the installed source scene.

The native thread prepares a new simulation and assembles the destination GPU scene and camera. Both scenes share
one AssetManager and resource budget while the candidate is prepared. The Player commits only after preparation
and the required GPU wait succeed. It then prunes unused assets and switches the runtime camera, input state,
and audio mix. A failed preparation leaves the source installed. A successful switch starts the destination
world with the existing game-owned run progress.

Additive regions use a different lifecycle. Nearby region scenes attach static props, colliders and enabled
single-clip looping animations to a persistent world. Distant regions can unload when the runtime no longer needs
them. The world keeps its simulation, camera and run state across those boundaries. Region-owned animation pauses
while unloaded. A returning clip resumes from its recorded fixed-tick phase when the source, index and rate match.
Configured residency budgets keep the current world playable if an incoming cell cannot be admitted.

A region listed in the project's `region_controls` starts unloaded. Named action presses request
loading or unloading on a simulation step. A shared action can request several regions at once.
If both actions for the same region fire on one step, unloading takes priority. The scheduler
still checks admission and safe release. [Set up runtime controls](../../editor-workspace.md#load-a-region-with-gameplay-actions).

## Play and restart Cinder Oath

Start at the introduction. Press **Enter** to skip to the vault. Use **W**, **A**, **S** and **D** to move,
and press **F** to attack when close to the Warden. Three landed hits finish the encounter.
In Editor Play, focus the Game view and use **Restart Run** to return to the startup scene with fresh progress.
Use **Stop** to return to authoring.

The shared GameSession retains game-owned progress during a scene transition.
[Typed progress](../../crates/runtime/README.md#game-progress) · [Windows quickstart](../../windows-editor-quickstart.md).

## Record and replay a playtest

Start the exported Player with its authored controls. Give recording a new absolute file path and replay an existing
trace from the matching saved project. Finish the recording by exiting the Player normally.

```powershell
.\game.exe --record-playtest 'D:\Playtests\arena-attempt.json'
.\game.exe --replay-playtest 'D:\Playtests\arena-attempt.json'
```

Use a separate process per run. Portable playtests use the saved project and its playable dependencies and require
an ordinary Player session with the authored input settings. [Record and replay in the Editor](../../editor-workspace.md#record-and-replay-a-playtest)

## Movement input profiles

The native window adapter maps winit physical keyboard keys and mouse buttons into platform-independent runtime
input types, preserving unidentified platform scan codes and extra mouse-button IDs. The default gameplay movement
mapping is WASD. To choose another four-key mapping, pass a UTF-8 JSON file:

```powershell
cargo run -p game --features native-examples -- --player --input-profile .\movement.json
```

```json
{
  "schema_version": 1,
  "movement": {
    "negative_x": "arrow_left",
    "positive_x": "arrow_right",
    "negative_y": "arrow_down",
    "positive_y": "arrow_up"
  }
}
```

`--input-profile` is accepted once in either launch mode; the default profile is used when omitted. The loader requires
a regular file, reads at most 4 KiB plus one overflow byte and rejects invalid UTF-8, unknown fields or unsupported
schema versions before opening platform/GPU resources. Relative paths follow the process working directory. Profiles
are explicit launch inputs; scene/project files do not automatically store or select them.

The profile changes controlled gameplay movement, including the native development harness's Play path. Camera arrows
and editor tool shortcuts retain their own controls and may overlap a chosen mapping. Held configured movement keys
can wake a static Play session; changing bindings or a movement target clears old movement and suppresses held input
until release. See [runtime input contracts](../../crates/runtime/README.md#physical-input-and-movement-profiles).

## Resource and timing limits

WindowRenderer owns GPU device/presentation resources; uploaded scene/cache owners must still release after idle and
before their device. FixedStepper defaults to 60 Hz with bounded catch-up. Projects can opt into
[rigid bodies and hinges](../../authoring-objects.md#connect-a-door-to-a-frame-with-a-hinge) on selected
scene roots. GPU timestamps measure an older completed command range and may be unavailable. Measure
frame times alongside draw and instance counts.

The standalone game schedules continuous redraws with WaitUntil at update-start plus approximately 16.667 ms, including
FIFO draw time in that deadline. Input and resize can wake it immediately; paused/static, unfocused, occluded and
minimized states wait. This is scheduling policy, not measured hardware cadence or a speedup result.

See [Compiler packaging](../../compiler/README.md) for the files the Player uses at startup.

## Checks

```powershell
cargo check --workspace --all-targets --locked --offline
cargo test -p runtime -p game -p renderer --all-targets --locked --offline
```

Use [Testing and validation](../../testing.md) for replay and windowed acceptance.
