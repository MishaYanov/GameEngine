# Angular editor workspace: create, edit and preview

The desktop Editor opens and creates projects, edits scenes in a native Vulkan viewport, and exports a standalone
Player. Use the Hierarchy to select objects, the Inspector to edit components, and the workspace tabs to switch
between scene authoring, game preview and specialized tools. [Objects, components and Props](authoring-objects.md)
walks through object creation, editing, reuse and Play. [Scene viewport](viewport-implementation.md) lists viewport
controls and native ownership.

## Configure game modules

Open a project in Edit mode. Choose **Game Builder → Setup → Validate** to check Player, Player Camera,
Input Maps, Spawning, Map and Lighting. **Build Essentials** prepares missing essentials for review.
For a new project, [choose a game profile](windows-editor-quickstart.md#start-with-a-game-profile)
to get a matching camera, map and optional gameplay.

For your own Rust rules, use **Gameplay · Blank** or **Gameplay · Counter** in **New Project**.
The [project gameplay SDK](game-app-developer/index.md) covers the module wizard, live values,
hot reload, checkpoints and export.

Open **Modules** and search for a step to configure it in **Setup**. Check the selected dependencies
before choosing **Review changes**. The preview lists creations, updates and removals. Choose **Cancel**
to revise the draft or **Apply Changes** to commit the reviewed setup as one edit.

| Module | Decision to make |
| --- | --- |
| Input Maps | Choose project bindings or an Input Actions asset. Use **Add New Action** to open the chosen map and add a named action. |
| Spawning | Review the start coordinates and any missing player or map steps together. Use **Back to Game Builder** from Terrain or World Builder to return to setup. |
| Map | Choose a preset, paint a **Sketch grid**, or capture static geometry. **Copy sketch to World Builder** turns the grid into a drawing for further changes. |
| NPC follower | Choose **Walk to destination**, **Follow player** or **Patrol between points**. For a patrol, set the wait at each end. **Pause near player** uses distance even through walls. Set it to zero to ignore proximity. |
| Key & door | Place a reachable key and the gate it opens. Check the route in Play. |
| Supply pickup | Place the pack on solid ground. Walk through it to collect it. |
| Movement animation | Choose an active character with Animation, a Character Controller and named clips. Map **Idle**, **Walk** and **Air** to the intended clips. |

Check movement and jump keys in **Input Maps**. After adding a project action in **Controls**,
choose **Apply Bindings**, close the dialog and choose **Save All**. For an Input Actions asset,
choose **Save Input Actions**. The new action goes in the base map and existing conditional
overrides stay in their layouts.

Deleting a generated Guide in the Hierarchy also removes its follower link. **Undo** restores both.
To rebuild a missing Guide, key or gate later, review and apply **NPC follower** or **Key & door** again.
Game Builder reuses a renamed rule on the pickup when it still connects the same player, pickup
and gate. If several rules match or their references conflict, review the pickup's **Native Behavior**
in the Inspector before trying again.

Use **Blueprints → Save as new** to keep the selected steps for reuse. **Capture selection** can use
eligible static scene objects as a layout. Export a saved `.gameblueprint.json` and import it from
the same tab in another project. Reconnect missing assets, inspect the draft and review changes
before applying. Save the scene separately with **Save All**.

## Configure an Expedition

Start with [Crossroads](windows-editor-quickstart.md#play-crossroads) to edit a working example.
For another project, open the startup scene in Edit mode and set up a local player, camera, spawn
and walkable map first. In **Game Builder → Expedition**, review **Scene settings** if a different
gameplay module is active.

1. In **World and survival**, choose a day length of 20–3,600 seconds, maximum health of 10–1,000
   and whether the beacon needs both supplies or either one. Toggle rain, schedules and wildlife
   independently. Edit **Story** to change the keeper's name, greeting and ending.
2. Set up controls for the local player. If you see **Project controls**, assign distinct keys for
   **Interact**, **Inventory** and **Heal**. For a player with an Input Actions asset, open
   **Player controls → Edit Input Actions** and bind `interact`, `inventory` and `heal` in that asset.
   The project input profile stays unchanged in this case.

   Choose **Enable expedition** or **Apply settings** before testing. **Reset to project** discards
   draft settings. If settings changed elsewhere, copy your edits, reset and reapply them.
3. In **Startup scene objects**, choose a separate active root for each role. Avoid terrain, water,
   Character Controllers and enabled Player Controllers. Each assignment takes effect immediately
   and supports Undo. Use collision-free roots for actors and pickups. The beacon and camp can have
   colliders.

   | Role | Placement |
   | --- | --- |
   | Keeper | Required. Place within speaking distance of the spawn with a clear sight line. |
   | Timber, oil | Both roles are required even with the single-supply rule. Use visible meshes. |
   | Beacon | Required. Bind the visible lantern mesh that turns gold on completion. |
   | Camp, herbs | Optional. Camp restores health. Bind herbs to a visible mesh for healing. |
   | Ranger, deer | Optional. Put the ranger inside a reachable house and leave the deer room to move along Z. |

4. Choose **Play Test**. Speak to the keeper, collect the selected fuel and light the beacon.
   Stop Play and **Save All** to preserve scene bindings and project settings together.

### Weather and character behavior

Expedition starts at 10:00. To see a storm quickly, set a 20-second day and enable **Rain and
exposure**. Rain builds after 14:00 and clears by 20:00. Watch the HUD for weather, health and trust.
Standing under a solid roof or close to camp or the ranger offers shelter. Rain can reduce health
to one. Use herbs or rest at camp. An authored environment profile on the startup scene takes over
lighting and weather, disabling Expedition storms and their exposure damage.

The keeper and ranger change positions with their schedules and turn toward nearby visible players.
Meet the keeper to earn village trust, then visit the ranger for a one-time gift. With ranger trust,
you can approach deer more closely before they flee. Open the pack to see the two standings.

## Draw a world

Start a blank project without setup and open **Agent → Project plan**. Choose **Survival** as the
profile. Under **Starting map**, choose **Village** for a settlement or **Crossroads** for a larger
map with woodland, a river and inns. Open the suggested map in World Builder.

You can also open **World → World Builder** directly and start with **Empty**, **Forest Clearing**,
**Village** or **Crossroads**. For the complete quest, actors, controls and design
documents, choose [Crossroads in New Project](windows-editor-quickstart.md#play-crossroads).

1. In **Buckets**, choose entries for the ground, plants or structures and adjust their weights.
   Pick a layer and draw on the map. Assign a bucket to the drawing, override a segment, or choose a
   specific entry to keep the asset choice fixed. For generated terrain, fit whole tiles inside the
   bounds and make the grid spacing divide each tile evenly.
2. Enable **Live preview** to refresh placements after completed edits. In **Inspector**, **Reroll layer**
   varies choices on that layer. **Blend layer edges** adjusts the falloff for ground drawings.
   On a ground, grass, tree or rock **Area**, set **Biome transition (m)** to fade the material or
   thin placements near edges and holes. Zero keeps the original coverage. The maximum is 128 m.
   Neighbouring placements can change when clearance or terrain changes.
3. Open **Review** after a live refresh, or choose **Generate World** for a manual preview.
   Check added, moved, removed and preserved objects. Choose **3D Preview** when available, then
   **Close 3D**. To retain a particular item, use **Inspect placement** and choose **Pin** or
   **Keep as scene object**. Regenerate after changing the draft.
4. Use **Apply Changes** to edit the scene. If the review spans several batches, choose
   **Apply first batch** and preview again after each batch. Drawing **Undo** revises a draft.
   Scene **Undo** reverses an applied edit.
5. For the survival example, return to **Scene → Agent → Project plan**. Review the remaining setup
   steps and apply them. [Run gameplay checks](#run-gameplay-checks), then save and play the scene.

### Buildings, streets and bridges

The Village starter lays out eight buildings. For one walkable building, draw a level rectangular
**Area** with four corners, no holes and sides of 4–16 m. The first edge faces the entrance.
In **Inspector → Build on this area**, set **Floors** and choose **Cottage** or **Workshop**.
Two floors require an entrance edge at least 6 m wide and a depth of at least 8 m for stairs.
For a settlement, outline a larger level area and draw paths to orient entrances. Set **Spacing**
to 6–128 m, **Workshops (%)** to the desired mix and **Candidate lots per 1,000 m²** to 1–200.
Choose **Fill with village**. Clearance and slope checks can reduce the final count.

Use a Paths bucket on a line 2–8 m wide. Set **Inspector → Path type** for the whole line.

| Path type | How to draw it |
| --- | --- |
| Street with sidewalks | Add three or more points for a curve. Leave level ground for 1.2 m sidewalks on each side. If the inside edge folds, widen the turn or narrow the road. |
| River with carved banks | Use terrain and a width of at least two grid cells. Set depth to 0.2–4 m and flow to 0–30 m/s. Curves follow the drawing. The water surface stays at Y = −0.01 m, so check bank heights in 3D Preview. |
| Short bridge | Use two points 2–24 m apart. Keep the banks within 12 cm of each other in height and the span clear. |

### Save a world blueprint

Use **Library → Save blueprint** to retain the drawing, buckets, seed and placement rules before
exporting a `.worldblueprint.json`. Use **Library → Import** at the destination and import custom
assets and layouts separately. For shared buckets, choose **Adopt changes** or **Keep current**.
Preserve the project's `authoring` folder, including `world-revisions`, for future edits.
The standalone game uses the applied, saved content.

## Plan from a design document

In **Game Builder → Design**, choose a template and click **New** or **Import .md**. Use **Guided**
to insert links or **Markdown** to edit the text. Save the document, then use **Validate & tasks**
to check references and prerequisites. For example, put these lines in the core loop of a game design.

```markdown
- [ ] Place the supplies [[task:pack]] [[setup:supplies]] [[check:supply-pickup]] | Walk through the pack in Play
- [ ] Add the gate [[task:gate]] [[after:pack]] [[setup:objective]] | The key opens the gate
```

Open **Agent → Project plan** and choose the saved document. Expand **Design tasks**. For the
example, choose **Review linked setup** on the supply task, review and apply the setup and
**Run gameplay checks**. Read the evidence and verify the acceptance text after the vertical bar.
Choose **Mark complete** to save the checkbox and unlock the gate task. Passing checks alone leaves
the checkbox unchanged. Resolve validation issues and save or discard unsaved text before accepting.

If a task was completed while you were editing, copy your changes before choosing **Discard…**.
Confirm **Discard** to load the updated document, then reapply your edits and save.

In Crossroads, choose the game or story document to see the same workflow with an existing quest.
`[[binding:keeper]]` checks a scene role and `[[check:expedition]]` requires a passing route.
The plan uses explicit setup links and dependencies. A checked task can need fresh evidence after
an edit. Use **Refresh plan** and rerun missing checks before reviewing dependent tasks.

You can plan locally with a private document. **Share with AI** grants access to the saved revision
for this session. Saving again ends that grant. Review and share the new text if needed.
[Use a connected MCP client](editor-mcp-clients.md#plan-and-propose-builder-changes).

## Run gameplay checks

In Edit mode, open **Playtest** or **Agent → Project plan**, then click **Run gameplay checks**.
Enable **Check after each builder edit** to run again after an apply in the current workspace.
The check runs project gameplay on a copy of the active scene. Use the persistent scene for a
streamed world. Check again after scene edits, scene switches or asset changes.

The report checks player and camera setup, ground at spawn, forward movement, falls, restart and
jumping where enabled. It also reports applicable NPC, key and supply interactions. A failed check
shows a suggested fix. Review and retest changes before accepting a design task.

In the Expedition startup scene, the automatic route follows the template's straight trail toward
negative Z. It uses the player's keyboard bindings for `move` and `interact` to meet the keeper,
collect timber and oil in either order and light the beacon. With the single-supply rule, either
pickup is enough. After the first pickup, the check restores a checkpoint in memory and verifies
the player's position and inventory. For turns, detours or a gamepad-only layout, test in Play and
[record the intended route](#record-and-replay-a-playtest).

For responsiveness, the performance panel's **UI frame interval · p95** shows the 95th percentile
of visible WebView frame intervals. Read **GPU time** separately for native rendering.

## Scene acoustics

Open **Scene Information → Scene Acoustics** to author axis-aligned rooms. The listener uses the highest-priority
room it occupies, with zone ID breaking ties. Configure dry and wet gain, decay, and damping. In an object's
**Audio Source** component, enable **Occlusion** for a spatial Effects source to attenuate and filter it through
solid authored collision. The Game viewport's **Bypass Acoustics** control compares the current Play run with
room and obstruction processing bypassed. The exported Player uses the same engine mixer and authored settings.

## Record and replay a playtest

Save All, then choose **Record Next Play** in the **Playtest** disclosure. Start the scene through **Play**.
Use **Export Playtest** to write the captured gameplay to a new JSON file. **Replay Playtest** loads a trace
through the native file picker and verifies the saved project and playable dependencies before entering Play.
Replay owns gameplay input until it completes or you cancel. **Compare Playtests** shows elapsed and sampled
idle time, ordered checkpoints, and the identities of saved traces from any project revision.

In **Scene Information → Playtest Checkpoints**, assign checkpoint names to existing sensors. The trace samples
positions every 12 committed fixed ticks and records checkpoint crossings. Scene transitions must come from
authored game behavior for replay. Play From Here uses an independent start and is unavailable while a portable
recording is armed. [Record and replay in the standalone Player](apps/game/README.md#record-and-replay-a-playtest).

## Open a desktop project

1. Start the Tauri editor using `python launcher.py --run client` or `dev.ps1 editor` from the repository root.
2. Open the `/editor` route and choose **File → Open Project…**. **New Project…** opens setup, creates authoring files without compiling a player, and opens the created manifest; cancellation/failure retains its path and an Open in Editor retry.
3. Select `project.json` in the native file chooser. Cancel leaves the installed workspace unchanged.
4. If the currently reviewed snapshot is dirty, choose **Discard and open** or **Keep current project** in the native confirmation dialog.
5. After successful candidate installation, the header shows the project name and unsaved state. **Game → Scene Information…** shows the active scene ID. Scene is the default view; its native viewport remains available for inspection during Play.

The start window and the **File** menu both offer **Reopen Last Project** after a successful open.
Choose **Recent projects** at startup or **File → Open Recent** to pick from up to ten recent manifests.
Removing an entry at startup only clears that shortcut. If you move a project, open its new `project.json`
to record the new location.

Opening requires the desktop bridge and embedded-viewport capability. The component disables it while opening, busy, playing or inside a transaction. Browser mode displays an unavailable state rather than inventing project data. The chooser filters JSON, but `ProjectLocation` still validates the required manifest filename, root and contained assets; choosing any JSON file does not make it a project.

`Editor.openProject()` loads capabilities, chooses a file, captures the reviewed snapshot and obtains explicit discard intent. `EditorService.openProject(manifest, options)` captures the expected revision **before** queued operations finish. It sends `expectedRevision` and `discardUnsaved` with the manifest path. Under the installation mutex, host `ProjectReplacement::validate` checks that revision against the current workspace, rejects Play/open transactions and requires discard permission for dirty state. Edits made during dialogs or candidate preparation cannot be discarded under an older reviewed revision. On conflict the component refreshes in-memory state; it does not silently retry opening.

The expected revision is null when no workspace is open. A direct caller replacing an existing project must supply or capture its current revision. `editor_open` is an older compatibility API and does not use this new guarded project-replacement path; it should not be treated as the UI's safe replacement contract.

## Connected controls and current limits

| Surface                   | Current behavior                                                                                                                                                                                   |
|---------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| File menu                 | Guarded New Project/setup/open-created flow and guarded native Open Project flow                                                                                                                   |
| Save Scene                | Calls `EditorService.save()` for the active authored scene; requires Edit, no transaction and overall dirty state. It does not save the manifest or other drafts                                   |
| Save All                  | Saves dirty retained scenes and project settings without switching scenes; partial failures preserve accurate remaining dirty baselines                                                            |
| Undo / Redo               | Sends typed commands; enabled from snapshot history availability and Edit/queue state                                                                                                              |
| Play / Stop               | Sends typed commands through the existing queue. Successful Play chooses Game. Stop returns to the previous authoring pane if it is available, or to Scene                                         |
| Game status / Restart Run | Shows the runtime scene and objective in Game and starts a fresh run from the configured startup scene                                                                                             |
| Scene / Game tabs         | Select the native view through editor-only actions. Arrows, Home and End move tab focus. Enter, Space or click activate a tab                                                                      |
| Hierarchy                 | Virtual parent/child tree, expand/collapse, stable-key selection, drag reparenting and Set Parent/Move to Root alternatives                                                                        |
| Inspector                 | Edits name/transform and typed component cards with separate Animation, Animator, Controls Graph, Audio and Behavior workspaces; linked members expose overrides and explicit update/revert/unpack |
| Runtime Inspector         | Game during Play exposes read-only handles, origins, component state and bounded entity pages through explicit Refresh                                                                             |
| Viewport tools            | Editor-only camera, grid/planes, selected collider outlines, projection/orientation, native picking and Move/Rotate/Scale handles                                                                  |
| Assets                    | Search by project path or name, open scenes, place models, copy prefabs, and edit and link Prop sources                                                                                            |
| Additive Scene View       | Compare up to five scenes and move selected objects between separate drafts. Bind optional gameplay actions for registered world regions.                                                          |
| Scene controls            | Switch retained scenes, choose startup/gameplay module, assign module-aware Gameplay Roles, register scene files and save the active scene at a new path                                           |
| Scene Flow                | Author project routes, reusable Timelines and streamed regions. During Play, inspect run status and test a manual route.                                                                           |
| Export Game               | Stage saved inputs, compile outside the document queue, retry a staged failure and explicitly run the remembered output                                                                            |
| Settings                  | File → Settings… offers an Appearance theme picker, a Keymap reference and Scene warming on supported hosts                                                                                        |
| Reload                    | Service API exists; the workspace does not expose a destructive Reload action                                                                                                                      |

The overall dirty flag can include project settings or inactive drafts. Therefore an enabled Save Scene button does not promise that the whole workspace will become clean. Use Save All before Export Game. [Project lifecycle](project-lifecycle.md) defines the separate saved baselines.

Gameplay options and role requirements come from the host module catalog, including per-scene overrides. The generic
module uses configured behaviors with the authored behavior settings. Collider fields and discrete sensor/layer changes
share the existing edit reservation, history and Save/Play barriers. Colliders is a view-only toggle: continuous cyan
outlines mark blocking shapes and dashed pink outlines mark sensors. Sensor overlaps provide fixed-step Enter/Stay/Exit
events. See [Objects, components and Props](authoring-objects.md) for component editing, source review and runtime inspection.

## Edit scenes together

In Edit mode, open **Game → Scene Information… → Additive Scene View**. Choose another registered
scene under **Scene to show** and click **Add to View**. The Scene viewport can show five scenes
including the **Active edit target**. Only the active scene is editable. Choose **Edit Scene** to
switch targets. **Keep Edits and Open** preserves the outgoing draft when prompted. **Remove**
hides a reference and keeps its edits.

To move a group, select it in the active scene and choose **Move Selection Here** on the destination row.
A successful move preserves world transforms and carries descendants. A child moved without its parent
becomes a root. Move a linked Prop as a whole. If the move would break a reference or duplicate an
object ID in the destination world, the Editor rejects it. Move the referenced objects together or
clear the conflicting reference. A transform requiring shear cannot be preserved.

**Undo** reverses a move across both drafts in one step. Use **Save All** to persist both files.
The set of visible scenes lasts for the editing session. To load a region during gameplay, configure
[world regions](#add-a-streamed-region).

## Bake NPC navigation from collision

1. Select 1–256 floor objects in the Scene, then open **Game → Scene Information… → NPC navigation**.
   Set **Clearance above selected floors** for the actor's height.
2. **Add Selected Floors** adds world-aligned box floors to the draft. For sloping or irregular floors,
   use **Replace Draft Cells from Collision**. It rebuilds the draft cells from selected box floors,
   Static Triangle Mesh colliders and Terrain Tiles. Mesh faces use a 45° walkable slope limit. Terrain
   follows each tile's slope setting. Solid box obstacles and higher selected surfaces limit usable space.
3. Review **Navigation JSON**. Replacement keeps the gate and follower lists. Fix gates that still
   reference old cell IDs. A gate needs a collider and two cells sharing a walkable edge.
   Assign each follower an `actor` key with a Character Controller and a `destination` key near the floor.
   For example, the following value for `followers` uses a 0.1 m arrival radius.

   ```json
   [{"actor": "npc", "destination": "goal", "arrival_radius": 0.1}]
   ```

4. Choose **Bake navigation**, close the dialog, then **Save All**. Toggle **NPC navigation** in the
   Scene view options to inspect the result. In **Play**, check the follower on slopes and at narrow passages.
   Rebuild and bake again after changing the floor geometry.

The draft accepts up to 2 MiB of schema 1 JSON and 2,048 cells. Reduce the selected area or simplify
the collision surfaces if the derived geometry exceeds the budget.

## Connect scenes with Scene Flow

Use a **Route** when crossing a doorway, finishing a cinematic, or moving to a new level should replace the current
scene. Use a **World Region** when the player should cross a boundary while staying in the same world.

### Author and test a route

1. Register two full scenes in **Game → Scene Information…**. In the destination scene, create an object where
   the player should arrive and note its object key.
2. In Edit mode, open **Game → Scene Flow… → Routes** and choose **Add Route**. Enter a unique **Route ID**,
   then choose the **From scene**, **To scene**, and **Arrival marker**. Leave **Arrival actor** empty to use
   the local player. Object suggestions come from the currently open scene. Enter object keys for another scene.
3. For a first test, set **Activation** to **Requested by gameplay**. Select **Apply Scene Flow**, then use
   **Save All** in the workspace toolbar. To abandon an unapplied draft, use **Discard draft**.
4. Open the source scene, select **Play**, then reopen **Game → Scene Flow…**. Select the route and click
   **Test Route**. This button requires the route's source to be the active runtime scene and no transition
   pending. Check the runtime scene in Scene Flow, then close the dialog and check the arrival in Game.
   If loading fails, Scene Flow offers **Retry Transition**. Use **Stop** to return to editing.

To connect a doorway, add a source collider configured as a sensor. Use **Enter sensor**, or choose **Interact
while inside sensor** and bind the action in the game's input layout. **Near the source sensor** preloads the
destination as the actor approaches. Set **Release distance** higher than **Preload distance** to avoid repeatedly
discarding and restarting preparation at the threshold. The activation still controls when the replacement occurs.

### Reuse a Timeline

1. Open **Timelines → Add Timeline**. Set its duration and add timed cues for camera cuts, imported actor clips,
   Audio Sources, material parameters, environment speed and subtitles. Environment speed and subtitles
   need no role. Bind each other cue to a named role.
2. Use **Add Scene Instance** to choose a scene and Timeline. For each role, bind the corresponding object in
   that scene. Reuse the same Timeline by creating another instance with that scene's own object keys.
3. To start it in-scene, provide an **Entry sensor** and **Triggering actor**. To start it after a route, select
   the instance under **Timeline on arrival**. A route can use **Timeline finishes or is skipped** and name a
   source-scene instance. Use **When a Timeline starts** to start preparing that route's destination during the
   cinematic.
4. Choose **Apply Scene Flow** and **Save All**. In Play, trigger the instance and check that its cameras, clips,
   audio, material changes and subtitles resolve as expected.

Choose **Set material parameter** under **Cue type**. Select one of the eight
[surface parameters](graphics-and-assets.md#surface-parameters) under **Material parameter**.
For a color transition, select **Saturation**. Set **Role ID** to
`surface` and bind it to an active static mesh in each scene instance. A cue at `500` ms with
**Saturation (0–1)** set to `1` and **Fade duration (ms)** set to `2000` restores full color
by 2,500 ms. The Timeline must run at least that long. A zero-duration cue changes the value
immediately. Skipping past an unfired cue leaves it unapplied. The [runtime](crates/runtime/README.md#runtime-material-transitions)
uses simulation ticks for the fade, rounding the absolute end time up to a fixed step.

Choose **Reflection** to animate the strength of the environment reflection. Set up
[reflection probes and planar reflections](graphics-and-assets.md#reflections) in the shared material.

For a visual wave, select **Displacement** and fade to `0.5` world units on a subdivided mesh.
Collision stays at its original height. Use a [State Machine height action](authoring-objects.md#resize-a-solid-surface-during-play)
when a solid platform and its collider need to resize together.

To hold environmental motion for two seconds, add **Set environment speed** at `500` ms with
**Environment speed (0–1)** set to `0`. Add a second cue at `2500` ms set to `1`. The Timeline
continues during the hold. You can also use **Set environment speed** as a State Machine entry
action. Choose which [effects follow environment time](graphics-and-assets.md#environment-time)
before testing in Play.

### Add a streamed region

Under **World Regions**, choose **Add Region** and select the **Persistent world** and a separate **Region scene**.
Give the region its minimum and maximum world coordinates and its preload and release distances. Region scenes
can contain static props and colliders and an enabled **Animation** set to a single looping clip. Keep the player,
camera, lights, audio, and gameplay components in the persistent world. Each loop pauses on unload and resumes
from its saved phase when the cell returns. Changing its clip or speed restarts the loop.

In the World Map, use **Residency budgets** to set the maximum resident cells and optional retained CPU source
and logical GPU asset byte limits. **Use Engine Defaults** clears that draft. After applying and saving, Play the
persistent world and check the World Streaming card as you move. If a cell cannot fit, the map reports the required
and permitted amounts, and the scheduler reevaluates after residency changes. A missing cell retains its Retry action.
The byte limits govern admission of streamed cells. The card reports a persistent-world baseline that already
exceeds a configured limit. Retained CPU source accounting covers model data and animation sources. Logical GPU
accounting includes shared assets and both sides of staged uploads. Renderer targets and driver allocations have
separate counters.
See [catalog validation](compiler/README.md#multi-scene-preparation-and-installation) for export requirements.

### Load a region with gameplay actions

Open the persistent world and register its [region](#add-a-streamed-region) first. Bind two different
gameplay actions in **Project → Controls and Input Layouts…**, for example `load_annex` and `unload_annex`.

1. Open **Game → Scene Information… → Additive Scene View → Runtime Additive Controls**.
2. Select **Region to control in Play** and enter the two action IDs under **Load action** and
   **Unload action**. Choose **Apply Controls** and **Save All**.
3. Enter **Play** in the persistent world. The controlled region starts unloaded. Trigger the load action
   and check that the region appears without restarting the world. Move clear of the region's collision
   geometry and trigger the unload action.

Several registered regions can share one action. Each request still uses the world's residency budgets.
An occupied region may remain loaded until release is safe. To restore proximity-based loading, select
the region, choose **Use Distance Streaming** and **Save All**.

## Inspector and Agent

Use **Inspector** for the selected Scene object or Prop. Create **Plane**, **Cube**, **Sphere**, and **Capsule** from
**Objects** or **Hierarchy → Create**. Add supported object features with **Add Component**. Open the specialist
pane on its existing component card. Use **Game** for scene information and lighting, and **Project** for physics
layers and input layouts.

Ordinary decimal fields show two decimal places. Viewing a value preserves its precision.
Typing `2.34567` into **Position X** previews and commits `2.35` without rounding the other axes.
Hold **Shift** while dragging an axis for finer adjustments. Nonzero values smaller than `0.005`
in magnitude use scientific notation so they remain visible.

In a [State Machine entry action](authoring-objects.md#animate-saturation-on-one-object), changing
**Material parameter** resets the target to the new parameter's default. Switching from
**Emission intensity** to **Dissolve** starts at `0.00`, even if you were still typing the previous value.

Choose **Dismiss error** to close a command error. If the Inspector could not cancel an edit,
choose **Discard edit** to retry cancellation before editing another field.

Switch the right drawer to **Agent** to ask about the current selection. **Pin** keeps that exact object while you
inspect another object. Expand **Question options** and choose a component under **Ask about**. Project
replacement clears the thread and pin. The answer displays the selection it captured, and **Show Object** or **Open
Component Editor** revalidates the target before moving focus. During Play, the Game tab shows the Runtime Inspector.

The Windows release includes the Agent worker and help files. Keyword lookup is available offline. For optional
generated answers, run an already installed local Ollama model and set `ENGINE_AGENT_OLLAMA_MODEL` in the Editor
launch environment. The worker accepts a loopback port through `ENGINE_AGENT_OLLAMA_PORT`.
[Agent package acceptance](testing.md#object-authoring-and-agent-package-acceptance)

### Let a local MCP client inspect the Editor

In Edit mode, open **Ask Agent → External MCP access**, allow read access, and copy the configuration.
The client can inspect the selection, search bundled guides and plan from shared design tasks.
Access expires after ten minutes. Enable proposal submission separately in Game Builder when you
want to [review a proposed change](editor-mcp-clients.md#plan-and-propose-builder-changes).
[Connect Codex, Claude, Cursor, or Gemini](editor-mcp-clients.md)

## One native surface, two views

`EditorWorkspace` owns `WorkspaceViewKind` (`scene-viewport` or `game-preview`) and mounts one persistent `SceneViewport` after a snapshot exists. Scene remains visible during Play, using the editor camera with read-only authoring tools. Game uses the runtime camera and hides editor decoration. Game while stopped shows explanatory empty content. Switching these tabs creates neither a second renderer nor a second simulation.

Game status sits beside the native child window. The runtime scene can change while the authored scene selector
still shows the scene you were editing. Restart Run restores startup and default progress, and Stop returns to
the retained authoring data. [Try the bundled course](viewport-implementation.md#15-scene-and-game-share-one-surface).

`SceneViewport` imports `EngineViewportDirective`, displays status/error feedback and exposes input/status/error outputs. It observes WebView overlays to clip or hide the native child and disconnects that observer on destruction. `refreshBounds()` is available after dock/drag movement that changes position without resizing. Directive/host queues retain bounds, visibility and teardown ownership; the wrapper does not own GPU uploads.

Windows child-window airspace constraints remain. The native project chooser/confirmation are host dialogs; the modal observer concerns WebView `dialog:modal` elements. `ViewportInteraction` now handles native spatial input directly. The adjacent Angular toolstrip sends view/tool actions through `ViewportEditorService`; camera notifications do not refresh authored documents. Internal asset dragging captures its WebView pointer and forwards normalized aperture positions instead of relying on HTML drag events over the child HWND.

The editor camera and grid/tool settings remain outside authored scene data and history. Native transform/placement/loading states lock competing Inspector authoring; ordinary camera navigation does not. Numeric Inspector edits and native handle gestures both use the existing typed scene commands and history. Picking/placement currently approximate model bounds, and rotation/scaling that cannot be represented by the scene's TRS format can be rejected.

Hierarchy supports arrow/Home/End navigation, typeahead and keyboard parenting. Reparenting commits the current Inspector draft, requests keep-world behavior and waits for Rust's accepted state. Virtual rows bound DOM size; tree construction and core transform work still depend on scene size. Visibility/layer controls and manual ordering remain separate work; prefab authoring uses Assets and the Inspector.

View actions are bound to their original frontend/native workspace contexts. Replacement clears stale gestures and Inspector previews; native generations and frontend counters are mapped as separate namespaces. Unfinished asset drags cancel on WebView blur, while a submitted load survives expected focus transfer to the native child and remains cancellable with Escape.

The old shared `EnginePortal`, EditorGridWrapper, EditorNavManager and separate left/right/bottom wrapper components have been removed/replaced in the current working tree. Use `SceneViewport`, `EditorWorkspace` and the generic persisted Drawer component for current integration. Existing design previews are separate from product wiring.

## Component scaffolding and design previews

From `apps/editor`, the new local schematics provide:

```powershell
npm.cmd run generate:ui -- asset-badge
npm.cmd run generate:panel -- scene-tools-panel
```

`ui-component` generates external TS/HTML/SCSS under `src/app/shared/components/<name>` with an `app-` selector. `editor-panel` generates under `src/app/modules/editor/workspace/<name>` with an `editor-` selector, an `EditorPane` import and a title input. Names must be lowercase kebab-case; reserved device names and case-insensitive destination collisions are rejected. These are fixed destinations, not arbitrary path options. The generated panel projects content; it does not add domain behavior, tests, a route or a workspace placement automatically.

`design-registry.mjs` now combines shared-component folders with named `.design.ts` previews, including preview-only entries. Workspace components can appear through those explicit previews; they are not automatically discovered by scanning the workspace tree. The current native-surface preview is `scene-viewport.design.ts`. The design registry and schematic tests are available via `npm.cmd run test:design-registry` and `npm.cmd run test:schematics`. Their existence is not a passed test result from this documentation task.

## Source map and verification

| Source | Responsibility |
| --- | --- |
| `apps/editor/src/app/modules/editor/editor.{ts,html}` | Open workflow, progress/error state and project-replacement intent |
| `modules/editor/components/editor-file-menu`, `editor-header` | File actions and project/scene/dirty header |
| `modules/editor/workspace/` | Workspace layout, toolbar, tabs, entity/assets/inspector panels and SceneViewport |
| `core/editor/editor.service.ts`, `core/editor/workspace/workspace-view.ts` | Shared queue/state, chooser/confirmation calls, expected revision and view-kind contracts |
| `core/editor/viewport-editor.{models,service}.ts` | View-only contracts/action queue, native state listeners and document-event coalescing |
| `modules/editor/workspace/viewport-toolbar`, `viewport-asset-drag.service.ts` | Adjacent controls and internal asset pointer-capture broker |
| `apps/editor-host/src-tauri/src/commands/{project,editor}.rs` | Trusted native dialogs and guarded candidate installation |
| `apps/editor-host/src-tauri/src/viewport{,_interaction,_tools}.rs` | Native window/render ownership, tool state and spatial math |
| `apps/editor/projects/editor-schematics/` | Local generator collection, name schema and external-file templates |

Frontend paths after the first row are relative to `apps/editor/src/app`.
Use the [desktop acceptance guide](testing.md#desktop-and-release-acceptance) to check focus, gestures and export.
