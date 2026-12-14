# Build the Windows Editor and export your first game

Build the Windows installer, install the Editor, then make and play your own copy of **Cinder Oath**. The exercise
changes the arena lighting and exports a standalone game you can share.
For a playable game in the standard Editor, [try Crossroads](#play-crossroads). To choose individual
setup steps, [start with a game profile](#start-with-a-game-profile). Both options work without the demo.

## 1. Build the installer

On the build PC you need x64 Windows, Rust and Cargo with the `x86_64-pc-windows-msvc` toolchain, Microsoft C++ Build
Tools and the Windows SDK, Node.js and npm, and the Vulkan SDK with `glslc.exe`. The renderer finds `glslc.exe` under
`$env:VULKAN_SDK\Bin` or on `PATH`. [First-time setup](usage.md#1-first-time-setup)
The launcher build uses the .NET Framework compiler at
`$env:WINDIR\Microsoft.NET\Framework64\v4.0.30319\csc.exe`.

Run these commands in PowerShell from the engine checkout. Change the paths if your checkout or build folder lives
elsewhere.

```powershell
Set-Location 'D:\Coding\Game Engine'

$buildCache = 'D:\BuildCache\Game Engine'
$cargoTarget = Join-Path $buildCache 'cargo-target'
$env:CARGO_HOME = Join-Path $buildCache 'cargo-home'
$env:npm_config_cache = Join-Path $buildCache 'npm-cache'
$env:TEMP = Join-Path $buildCache 'temp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Force -Path $env:TEMP | Out-Null

npm.cmd ci --prefix apps/editor
if ($LASTEXITCODE -ne 0) { throw 'Editor dependency install failed.' }

npm.cmd ci --prefix apps/admin-dashboard
if ($LASTEXITCODE -ne 0) { throw 'Dashboard dependency install failed.' }

$out = "D:\Builds\Game Engine\$(Get-Date -Format 'yyyyMMdd-HHmmss')"
.\apps\editor-host\build-windows-release.ps1 -IncludeDemoProject -OutputDirectory $out -CargoTargetDirectory $cargoTarget
```

The script prints the installer path and the portable Editor folder. It builds the Editor and Player from the same
checkout. `-IncludeDemoProject` includes the editable Cinder Oath sample used below. For the standard
**Game Engine** installer, omit that switch and [start with Crossroads](#play-crossroads) after
installation. The optional Admin Dashboard is inside both installers.

The example puts installer output, Cargo targets, Cargo's dependency cache, npm's cache, and temporary build
files on `D:`. Changing `CARGO_HOME` selects a separate dependency cache, so populate it before using `-Offline`.
Build tools must already be available on `PATH`. The installer and portable Editor are separate from the Cargo
target directory, so cleaning that target directory leaves the packaged files available.

| Output                                                | Use it to                                                                                             |
|-------------------------------------------------------|-------------------------------------------------------------------------------------------------------|
| `Game Engine with Demo Projects_0.1.0_x64-setup.exe` | Install the Editor with Cinder Oath. The filename follows the version in `apps/editor-host/src-tauri/tauri.conf.json`. |
| `Editor\game-engine-editor.exe`                       | Run the portable Editor. Keep the entire `Editor` folder, including its `release` subfolder.          |
| `Editor\game-engine-launcher.exe`                     | Verify files or [manage updates](apps/editor-host/README.md#windows-launcher-and-updates) for a configured release channel. |

For just the portable folder, add `-PortableOnly` to the build command and install only the Editor’s npm
dependencies. [Release packaging details](apps/editor-host/README.md#development-and-packaging)

## 2. Install and open the Editor

1. In File Explorer, open the output folder from step 1 and double-click the `*_x64-setup.exe` file. Use a setup file
   from a trusted build. Local builds without a signing configuration produce an unsigned installer.
2. Follow the setup prompts. On a fresh interactive install, choose **Yes** at the Admin Dashboard prompt to add logs,
   performance metrics, and a task board. Choose **No** to install the Editor only.
3. Open **Game Engine with Demo Projects** from the Start menu. If you installed the optional Dashboard, use its
   separate **Game Engine with Demo Projects Admin Dashboard** shortcut. To verify files or use a
   configured update channel, open **Game Engine with Demo Projects Launcher**.

The installed Editor needs WebView2 and a Vulkan-capable graphics driver. Setup can download WebView2 if it is missing.
Creating and exporting a project from the installed Editor works without Rust, Node.js, or the source
checkout. [Editor desktop host](apps/editor-host/README.md) · [Admin Dashboard](apps/admin-dashboard/README.md)

To use an external AI client with the Editor, see [Connect Codex, Claude, Cursor, or Gemini](editor-mcp-clients.md).

## 3. Make your own copy of Cinder Oath

1. Create a folder for editable projects, such as `D:\Projects`. In the Editor, choose **File → Open Demo Project…**.
   If you are on **Create a project**, select **Cinder Oath demo** in **Start with**.
2. Set **Project name** to `Vault Trial`. Use **Browse…** to choose `D:\Projects` as the **Destination folder**, then
   click **Create project**. The Editor creates and opens `D:\Projects\Vault Trial\project.json`. If the project was
   created but did not open, use **Open in Editor**.
3. Open **Game → Scene Information…**, select `scenes/vault.json` in **Scene**, then close the dialog. This scene
   contains the arena.
4. Select **Cold overhead fill** in **Hierarchy**. In **Inspector → Light → Edit**, set **Intensity** to `0.9`,
   choose **Apply Component**, then click **Save All** in the workspace toolbar.
5. To preview the whole game, return to **Game → Scene Information…** and select `scenes/oath.json`. Click **Play** and
   click inside the **Game** view to give it keyboard focus. Watch the introduction or press **Enter** to skip it. Use
   **W**, **A**, **S**, and **D** to move and **F** to attack. Close in on the Warden and land three hits to win. Click
   **Stop** when you are done.

Editor Play starts from the scene you have open. The exported game starts from the project’s startup scene, which is the
introduction in this sample. To reopen the editable version later, choose **File → Open Project…** and select
`D:\Projects\Vault Trial\project.json`. [Scenes and saves](project-lifecycle.md#documents-switching-and-history) · [Editor authoring](scene-editing.md)

## 4. Export and play the standalone game

1. Create a separate output folder, such as `D:\Game Builds`. In the Editor, stop Play and click **Save All**. Apply or
   close any pending editor dialogs before exporting.
2. Click **Export Game…** in the workspace controls and select `D:\Game Builds`. The Editor creates
   `D:\Game Builds\Vault Trial`. If that folder already exists, choose a different output parent for this build.
3. Click **Run Exported Game**, or exit the Editor and double-click `D:\Game Builds\Vault Trial\game.exe`. Reaching the
   arena from the introduction confirms the standalone game can load both scenes.
4. To share the build, zip the whole `Vault Trial` export folder. Keep `game.exe`, `project.json`, and `assets`
   together. Share the Editor installer separately if the recipient also needs to edit projects.

The export contains the saved project and the same Windows Player that ships with the Editor. Use the project under
`D:\Projects` for further edits. [Export behavior](project-lifecycle.md#build-and-playerheadless-behavior)

## Play Crossroads

1. On the startup screen or in **File → New Project…**, select **Crossroads · Survival adventure**
   under **Start with**.
   Choose a name and destination, then **Create project**. This template creates an editable village,
   woodland, river, player and quest. No extra setup or demo assets are required.
2. Press **Play**, click inside **Game** and press **E** near Mira. Use **W/A/S/D** and mouse look.
   Follow the gold bands along the trail. Press **E** beside the timber on the left, then beside the
   oil on the right. Press **I** to check the pack. Reach the lantern and press **E** to light it.
3. For a detour, visit the ranger in the west cottage after speaking to Mira. Take shelter during
   rain, collect herbs and press **H** to heal. Use **E** at camp to rest.
4. Stop Play. Open [Game Builder → Expedition](editor-workspace.md#configure-an-expedition)
   to edit the rules or **Agent → Project plan** to check the included game and story tasks.
   [Export the game](#4-export-and-play-the-standalone-game) using your chosen project name.
   In the exported game, press **F5** to save, quit, reopen `game.exe` and press **F9** to
   [resume](apps/game/README.md#save-and-resume-an-expedition). **F10** starts a new run.

Keep the original project folder to edit the quest and reuse the world blueprint. The exported
game contains the playable assets. The editable drawings and design documents stay in `authoring`.

## Start with a game profile

1. In **File → New Project…**, choose **Blank project** under **Start with**. Set **Game profile** to
   **Third-person adventure**, choose a name and destination, then click **Create project**.
2. Game Builder opens with a draft. Choose **Review setup** and check the player, orbit camera,
   courtyard, key and door. Click **Apply Changes** to add them together.
3. Choose **Play Test**, click inside **Game** and walk through the key to open the door.
   Stop Play and click **Save All**. Follow [the export steps](#4-export-and-play-the-standalone-game)
   using your own project name and startup scene.

| Game profile | What to try |
| --- | --- |
| First-person (FPS) | Choose **Build Essentials** and test the eye-level camera in a room. |
| Third-person adventure | Collect the key and watch the gate open in the courtyard. |
| Survival | Collect a supply pack, or [build a village first](editor-workspace.md#draw-a-world). |
| 3D platformer | Jump over raised obstacles and collect the finish pickup. |
| Top-down RPG | Move around the courtyard and watch the companion follow under an orthographic camera. |

Reopening a project leaves its current setup in place. Open [Game Builder](editor-workspace.md#configure-game-modules)
to add individual modules later.

## Start from a blank project

1. Choose **File → New Project…** and leave **Start with** on **Blank project**.
   Choose **Blank · start without setup** for **Game profile**. The new project opens its Main scene
   with a Game Camera and a directional light.
2. Choose **Objects → Plane**. Select it in **Hierarchy**, open **Inspector → Add Component**, and choose
   **Collider**. A Plane starts with a thin Box collider. Resize the Plane from **Transform** to make a floor.
3. Choose **Objects → Capsule** to add a capsule-shaped mesh. Use **Add Component → Collider** for its collision
   shape. Use **Objects → Player Controller** if the project needs a controllable player object, then assign the local
   player through **Inspector → Scene roles**. Choose **Project → Controls and Input Layouts…** to edit bindings.
4. Choose **New Folder…** in Hierarchy. Click and hold an object's row, then drop it on the folder row. Open the
   object's Inspector card to edit its binding or launch its dedicated workspace. For example, choose **Open
   Animation** on an Animation card to open the bound clip.
5. To reuse a selection, open its Hierarchy context menu and choose **Create Prop from Selection…**. Choose the
   resulting asset in **Assets** and use **Place Linked Prop…** or **Place as Copy**. Open the asset in **Prop
   Workspace** to edit its source with its own undo history, and use **Show in Assets** to find the source again.
6. Choose **Objects → Point Light** to add a lamp. Place it with **Transform** and use **Inspector → Light → Edit**
   for color, intensity and range. Use **Game → Scene Information…** for the scene camera and environment, and
   **Project** for physics layers and input layouts. Choose **Save All** and **Play** to check the result.
   [Author scene lights](authoring-objects.md#add-a-point-or-directional-light)

Import a model through **Assets → Import → Import GLB…**. Confirm the asset operation, then select
the model and choose **Add to Scene**. Select the object in Hierarchy and choose **Frame Selection** to position the
viewport around it. For several models, use [GLB packs](graphics-and-assets.md#import-or-reimport-a-glb-pack).
[Editor workspace and authoring tools](editor-workspace.md) · [Scene editing](scene-editing.md)
