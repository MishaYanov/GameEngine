# Editor authoring workflow

## Windows desktop release gate

The desktop pipeline builds the standalone Editor into a disposable D: directory and drives its Angular
WebView, native viewport, and Windows dialogs. Jenkins polls `main` through `game-engine-editor-desktop`.
`game-engine-editor-desktop-branch` accepts a trusted branch for a manual run. Select Release on the
candidate revision for the ten-minute authoring soak, and select the demo profile when that is the
distribution target. The Windows worker needs the `engine-windows-vulkan` label, a workspace on D:, one
executor in a signed-in desktop session, PowerShell 7, Node, Python, MSVC Rust tools, WebView2, and
`VULKAN_SDK` set.
The controller also requires the JUnit plugin listed in `ci/jenkins/plugins.txt`.

The local entry point is `apps/editor-e2e/run-windows.ps1`. It can build from source or accept an exact
existing portable package using `-PackageDirectory`. It checks the package hashes before and after,
requires every named test to run, and reports test failures, skipped or missing cases and preflight errors.
Jenkins keeps the test reports. Builds, browser profiles, project copies, exported games, and logs are
temporary and removed at the end of the job.

The new cases exercise GLB Import and Export Game through real Windows pickers, save conflicts and
retry across a fresh Editor launch, terrain capture loss, keyframe dragging and native Ctrl+S,
live Animator transitions, particle sprite failure recovery, graph compilation, and linked Prop
placement and cancellation. The native Animation test exposed Ctrl+S being filtered when the isolated
preview had focus. The viewport now forwards the nonrepeating save shortcut to the Angular command.

Verified locally on a newly built engine-only package from the working tree over `390ebe6`. All 41
required cases passed in the final Core run. The same 14-file payload completed 50 authoring cycles over
600 seconds. The Release run used the earlier native input and keyframe reopen fixtures, whose timing
issues were corrected and rechecked in Core. The UI export launched the matching Player from its own
files after the source fixture was moved. A real failing assertion, missing Vulkan prerequisite, and
competing desktop run all failed the gate and left no run directory. The local Jenkins controller
refused the connection, so Jenkins job execution and the demo profile remain unverified.

Tested Editor SHA-256 is `6A3940F456868D6693E885F0A8DCDEB01A4D00341EA3C287672BE354179A29ED`.
Tested Player SHA-256 is `F4FCABF23E6BBFD0D8D7391A4F853E2942B7957828285D926CAC1FB52E992E4C`.
Removed 3.47 GiB of task files and verified the D: scratch directory is gone. The installed Editor and
Player and the castle manifest and scene still match their recorded hashes below.

## December 8, 2026 · Unity-inspired authoring workflows

The working tree remains based on `390ebe6`. Save All runs from every authoring view. It applies pending
scene drafts, writes scene and Prop owners before clips and Animators, and reports each file outcome. A
failed file leaves its draft available and independent documents can still save. Ctrl+S uses the active
Animation, Animator, Prop, or modal document where applicable.

- Particle Designer groups emitter settings and adds an Edit-mode Scene preview using runtime collision,
  pooling and seed behavior. A failed preview texture stops that preview and leaves Scene usable.
- Terrain accepts click or drag strokes across adjacent authored tiles. The final pointer position is
  included even when Windows coalesces movement. Commit publishes one undoable edit. Paint choices come
  from the selected tile's layers.
- Animation aligns editable transform tracks and keyframes on one timeline. Imported clips have playback
  and looping. Animator reviews clip changes explicitly, and Runtime Inspector follows live state and blend.
- Material Graph previews the compiled Base Color and saves through its owning scene. Linked Props support
  reviewed surface placement, snapping, cancellation, and Undo, alongside numeric placement.

All 1,111 Angular tests, 22 Rust particle tests, and 65 native viewport tests passed. Eight packaged desktop
cases qualified castle save and reopen, particle viewport stability, independent scene conflict reporting,
clip identity, material preview and save, linked placement and Undo, and terrain sculpt, paint, reopen, and
export to Player. The castle checks used disposable copies. The live castle scene and manifest hashes match
their original values. The installed Editor passed the Particle Designer viewport check, and the installed
Player presented the live castle successfully.

The in-place Windows update changed three files in the existing 14-file installation.
Editor SHA-256 is `5EAC78C67CA782AD447E96A2260C4730C7133CC85D1E1DF289D8969A25B2CEB6`.
Player SHA-256 is `18C53537EC40036F92F2414380B003E9A1EAD7E7AD0DAE70CC46A885DFF0F74B`.
Removed 5.2 GiB of temporary builds, profiles, disposable projects, logs, and rollback files. The task
directory on D was verified absent.

The independent reviews covered security, Angular refactor and state ownership, verification, Rust practices,
and documentation. The published Editor Workspace, Project Lifecycle, Viewport Implementation, and Authoring
Objects guides still describe the earlier workflows. The terrain brush requires authored tiles, Material
Graph compiles Base Color, and Animator uses the engine's single-layer controller.

## December 7, 2026 · Animator clip loading

Local on `main` over `390ebe6`. **Load Authored Clips** passed the native workspace generation to the Editor service,
which checks the frontend workspace generation and could reject the request. Both clip reads now use the frontend
workspace generation directly. Imported GLB metadata also keeps the scene revision check. The Animator shows loading,
empty and success states, and reviewed options stay with the matching graph document and source.

149 focused Angular Editor tests passed across Animator, Animation, Particle Designer and the Editor client. The
change has not been packaged or exercised in the native desktop app. The next architecture comparison can use this
clip-loading flow and Particle Designer as bounded candidates for a native UI prototype.

## December 7, 2026 · Save and authoring regressions

The packaged baseline `504D573E7FC92F5A` filled the command queue after opening the castle rain
emitter. The replacement includes the particle preview fix that keeps sprite reads from subscribing
to the queue. Save All stays available in Animator and writes its draft along with pending scene
changes. Particle Designer can apply a preview to the scene or save the scene immediately.
Terrain keeps commit and cancel controls visible when scrolling and shows when a scene contains
imported meshes instead of sculptable tiles.

The Angular production build and all 1,102 Angular tests passed. The packaged editor saved the
castle copy's particle settings from the modal, then saved another particle change and the
Animator name and looping state together. Both survived reopening. The packaged Terrain test
created two tiles, sculpted and painted across their seam, and reopened and exported the saved
revisions. Alderbrook's imported terrain mesh still requires editing in its source model.
The existing Windows installation was updated and all files matched the verified package.
Editor SHA-256 is `7399C78736E7931707120A69592208B5F21F36249A64D2D6A1A0EB32CEB4B669`.
Player SHA-256 is `B106E7198D9CD5DC2ABFCA7504D9EED3144F8A9E4E1ED9ADD5DBFC06159256E2`.
The installed Player presented the live castle successfully and the scene hash matched its
pre-test value. Temporary builds, test projects, profiles, and the installation rollback copy
were removed after verification, reclaiming 4.79 GiB on D.

## December 6, 2026 · Angular authoring tools

The next editor pass is local on `main` over `50fca83`. The working tree also contains
independent world, renderer and playtest work. Keep those changes when integrating. The Windows
build uses a fixed copy of the combined sources and a separate D drive cache because the other
build was changing shared Rust artifacts. Later unrelated world changes require their own rebuild.
No developer documentation or authored castle data was changed.

- **Find and organize.** Ctrl+Shift+P searches commands, objects, assets, settings and saved views.
  Scene camera bookmarks restore a native camera pose. The Hierarchy supports selection groups
  and filters such as `asset:stairs missing:collider`.
- **Workspaces.** Layout exposes Level design, Lighting, Animation, History, Performance,
  Lock Inspector and Four views. Locked cards follow their objects independently and edit local
  transforms. Select the object for full component editing. History follows the native session
  undo cursor and checks revisions between steps. Performance samples the visible viewport
  and native process memory once per second, retaining up to 60 samples while open.
- **Four views.** The main Scene remains editable. Top, front and right are bounded CPU
  projections of native picking meshes. Drag to pan, scroll to zoom and click to select.
  Frame enables Cut, which clips foreground geometry at the selection in that pane and starts
  picking from the same plane. All restores full depth. Large scenes can fall back to labeled
  bounds. The cutaway was added after the mountain hid the keep in two of the first captures.
- **Visual checks.** Problems offers an explicit scene scan. Support gaps, large overlaps
  and missing individual colliders are review hints. A shared collider or intentional overlap
  can be valid. Groups cap at 500. Scene surface modes include slope, normals, diffuse lighting,
  triangles per mesh part and additive mesh overdraw. Overdraw excludes water, wet overlays and UI.
- **Presentation.** Standard density, tool hints, grouped controls and an Import menu accompany
  rotatable saved model previews, a base-color material sphere and pausable particle previews.
  Particle previews approximate motion without scene collision. Expand the preview for more space.

The installed engine-only package remains at `D:/Builds/Game Engine/Editor`. Its editor SHA-256 is
`504D573E7FC92F5AC8539BF82CC33C244127D9224841E768034DF4FC8F8B740B`. The Player SHA-256 is
`62BC432F1CD791EECD3BE5C2FF37A1F7457F0C7BFBDA0F9584A54B9C90119763`. The Player startup
smoke test presented Alderbrook successfully. The installed editor opened 15,142 objects,
scanned 12,674 loaded meshes and showed the keep through foreground terrain in all three
projections. The scene file hash stayed unchanged. See `target/editor-design-review/next-*.png`.

The production build and 1,061 Angular tests passed. Native checks passed 209 host tests,
17 bridge contracts, three core editor tests and the renderer overdraw check. One opt-in
host export test was ignored. Fourteen packaged desktop cases passed, including expansion
and Escape in Assets, history jumps, independent transform editing, layout persistence,
native picking, cutaway picking, search and camera recall. The Cinder Oath transition case
requires the optional native example module and failed on the engine-only build. A separate
stock First Playable test verified that simulation ticks advance with Layout open. The original
transition passed on a temporary build with the module enabled. All 14 installed files matched
the stock release. Temporary packages, private caches, test profiles and rollback files were
removed after verification. Logs remain under `target/next`. No changes were staged or committed.

## December 5, 2026 · Angular desktop workspace

Both editor milestones are complete locally on `main`, based on `4c87fa9`. The goal was to keep
the Scene usable while improving selection, layout and component editing. The commit was assembled
and tested in an isolated checkout so concurrent world and renderer work can remain pending.
The installed Windows package includes that local work, including the landscape rail. Rebuilding
the commit alone gives the editor for the base engine. The developer site and castle data are unchanged.

- `apps/editor` owns the theme, icons, Windows header, compact toolbars, project layouts, docking,
  temporary or pinned Assets, and searchable Inspector. Numeric properties support draft copy,
  paste and reset. Specialized subeditors retain their own controls. Whole-component paste needs Apply.
- Hierarchy supports saved filters, folder colors, selection history and temporary isolation with
  `/`. Isolation includes descendants and preserves previous visibility and picking restrictions.
  Lighting and environment remain visible. Play is unaffected.
- The Scene cube supports drag, keyboard orbit and 26 snap directions. Move the tool groups using
  their grips or configure them under Scene view options. Narrow viewports dock them automatically.
  `apps/editor-host/src-tauri`, `crates/bridge` and `crates/runtime` handle native input, clipping,
  panel windows, mesh filtering and thumbnails. The thumbnail capability lives in `crates/engine-core`.
- Both Angular production checks passed. The integrated suite passed 1,035 tests. The isolated
  checkout passed 981 Angular tests, 194 host library tests and 16 bridge contract tests.
  The host suite skips its opt-in release export test. The sample-enabled isolated build also
  passed all four workspace and viewport popover desktop cases, including the timed Play transition.
- All ten selected Windows checks in `apps/editor-e2e` covered startup, layouts, detached Assets, thumbnails, native
  picking, isolation, gizmo drag and Undo. Inspector keyboard search, reset, paste and Ctrl+Z were
  exercised in the packaged app. Cross-window drag and drop remains unverified.

Updated the existing engine-only package at `D:/Builds/Game Engine/Editor` and verified its files.
Editor SHA-256 is `4FC8DC6BF1A4046CDDF564BEC4896F3FA154C5A6A4F342E8F50050E138B30202`. The installed Player passed the Alderbrook smoke test.
The editor rendered the unchanged scene at 1280 × 800, 1440 × 900 and 1920 × 1080. Local captures
are under `target/editor-design-review/workspace-*.png`. No known blocker remains. When integrating
the world changes, rerun the desktop layout and viewport tests with an isolated profile on D.

Status on 2026-11-26 · Windows authoring update verified in the local checkout on main at cc0e6b9, with existing staged
and working-tree changes preserved.

The expanded review began by 19:56 UTC on November 25. The requested minimum five-hour window runs through 00:56 UTC on
November 26. Build, test, temporary, and evidence files go to D:.

## Acceptance

Create a scene and object through visible commands. Keep viewport, hierarchy, and object Inspector selection in sync.
Make long options readable with the mouse and keyboard. Open an asset from Assets in Edit and browse its identity during
Play. Open a saved animation by identity, edit it, save it, and reopen that same clip. Exercise transform arrows, grid,
and Wireframe in the native renderer. Check those workflows in a packaged Editor at desktop and narrow sizes.

## References and decision

Unity exposes object creation and selection in Hierarchy and separates file browsing by scope and type. Its Animation
view opens clips against a scene object. The useful behaviors here are direct creation, a consistent selection target,
explicit search scope, and a clear difference between opening a saved clip and creating a new
one. [Unity Hierarchy](https://docs.unity3d.com/6000.0/Documentation/Manual/Hierarchy.html) · [Unity Project window](https://docs.unity3d.com/6000.0/Documentation/Manual/ProjectView.html) · [Unity Animation window](https://docs.unity3d.com/6000.0/Documentation/Manual/animeditor-UsingAnimationEditor.html)

Unreal connects viewport and Outliner selection to Details, exposes Actors through a placement workflow, and keeps a
file-oriented Content Drawer. Apply those relationships using this editor’s own controls and visual
design. [Unreal Editor](https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-editor-interface) · [Unreal actor placement](https://dev.epicgames.com/documentation/en-us/unreal-engine/placing-actors-in-unreal-engine)

Godot keeps scene nodes, files, and inspected properties visible as separate concepts. Its dedicated Animation panel
works with a selected player or animation resource and an object
preview. [Godot editor](https://docs.godotengine.org/en/stable/getting_started/introduction/first_look_at_the_editor.html) · [Godot Inspector](https://docs.godotengine.org/en/stable/tutorials/editor/inspector_dock.html) · [Godot animation](https://docs.godotengine.org/en/stable/tutorials/animation/introduction.html)

Keep Angular and Tauri for this pass. Qt Widgets offers mature tree, docking, and menu controls. The straightforward Qt
port would still host a separate Vulkan native window. Qt documents that this window stacks above normal widgets. A
texture-composited Qt design is viable with a Vulkan render target and synchronization bridge. Neither path repairs the
current animation identity or editor command feedback on its own. First measure and fix the current workflows through
real desktop
tests. [Qt window containers](https://doc.qt.io/qt-6/qwidget.html#createWindowContainer) · [Qt Vulkan window](https://doc.qt.io/qt-6/qvulkanwindow.html) · [Qt texture composition](https://doc.qt.io/qt-6/qrhiwidget.html)

## Review passes

For each coherent change, record a comparison to the relevant engine workflow, inspect the implementation and error
boundaries, run focused regressions, then repeat the integrated desktop interaction at a second size or state. Record
the observed outputs and limits in each case.

## Checkpoint

D:/Builds/editor/Workspace Update is a checkpoint with the initial Assets toolbar, workspace actions, Material close
prompt, grid and Wireframe, Move picking, New Scene, and Animation preview changes. Before the expanded pass, 814
Angular tests, 68 focused native viewport tests, 3 New Scene native integration tests, and the Windows Vulkan smoke
passed. Current ownership covers Inspector, existing animation, and Assets through parallel agents. Main ownership
covers creation, shared menu and picker layout, reference comparison, desktop E2E, and release integration.

## Workflows checked against other editors

| Area                   | Reference behavior                                                                                                                                              | Game Engine acceptance                                                                                                                                                                                                                                                             |
|------------------------|-----------------------------------------------------------------------------------------------------------------------------------------------------------------|------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| Hierarchy and creation | Unity Hierarchy and Unreal actor placement create an object inside the current scene. Godot adds scene nodes from its scene tree.                               | Create primitives, cameras, lights, or a controller through **Create Object**. The created object is selected and visible in the Hierarchy, its Scene viewport, and Inspector. Folder membership and parent attachment are explicit.                                               |
| Inspector              | Unity and Godot expose selected object properties and contained components. Unreal shows Details for the Outliner or viewport selection.                        | A persistent object heading precedes local Transform and Components. Component editing stays on its subject and returns focus to the action that opened it. A linked Prop source is opened in the Prop workspace through an explicit action.                                       |
| Assets                 | Unity searches inside a Project browser, Unreal Content Drawer keeps a browsable project collection, and Godot's FileSystem shows the project path.             | Search across the project or browse one folder. Common filters stay visible. More types shows optional catalog kinds. Saved authoring references and game audio are discoverable by path, including browsing while Play runs.                                                      |
| Viewport               | Unity positions objects with dedicated transform tools. Unreal highlights the active axis and offers Immersive Mode. Godot's distraction-free mode hides docks. | Move, Rotate, and Scale have distinguishable native controls. The exact visible handle is picked, captured drags show the active axis, and a single Undo restores a complete drag. Maximize Scene leaves view and transform tools reachable and restores the existing dock layout. |
| Animation              | Unity Animation view, Unreal Sequencer, and Godot's Animation panel lay out time horizontally and connect an animation to a visible subject.                    | Imported clips play against the chosen object. An authored asset opens in the Timeline with its actual name, path, and live preview. The full-width Timeline uses object names for tracks where available. Saving edits preserves the asset identity.                              |

[Unity positioning](https://docs.unity.com/en-us/engine/6000.0/manual/working-with-scenes/scenes-manage-gameobjects/positioning-game-objects) · [Unreal Content Browser](https://dev.epicgames.com/documentation/unreal-engine/content-browser-interface-in-unreal-engine?lang=en-US) · [Unreal Viewport controls](https://dev.epicgames.com/documentation/en-us/unreal-engine/viewport-controls-in-unreal-engine) · [Unreal Sequencer](https://dev.epicgames.com/documentation/en-us/unreal-engine/sequencer-cinematic-editor-unreal-engine?lang=en-US) · [Godot 3D editor](https://docs.godotengine.org/en/stable/tutorials/3d/introduction_to_3d.html)

## Qt comparison

Qt Widgets would provide built-in dock placement, floating panels, model/view trees, and layout persistence. Reusing the
current Vulkan child window in a Qt dock would retain native stacking and require explicit keyboard and pointer handoff.
Qt's render-to-texture route is different work. It would integrate a render target and Vulkan synchronization with the
UI compositor, then revalidate resize, modal dialogs, rendering, and input across platforms. The Qt Rust bridge can
carry typed signals and properties, but its standard bindings do not implement the whole Widgets API. Scene ownership,
asset identity, preflight, and undo would still need the same engine command model in either
shell. [Qt docking and layout state](https://doc.qt.io/qt-6/qmainwindow.html) · [Qt native child window constraints](https://doc.qt.io/qt-6/qwidget.html#createWindowContainer) · [Qt composition with QRhiWidget](https://doc.qt.io/qt-6/qrhiwidget.html) · [CXX-Qt bindings](https://github.com/KDAB/cxx-qt)

The packaged Angular/Tauri editor demonstrated native pointer editing, viewport focus and render resizing, and Vulkan
depth after the fixes. Qt did not offer a simpler route to the reported outcomes. A real Qt benchmark would need Qt
installed and a working engine surface integration. The comparison did not measure a separate Qt implementation.

## Findings from repeated review

1. Workflow and reference review connected selection, object creation, file browsing, and Timeline reopening to their
   authoritative native IDs.
2. Implementation review found three cross-layer failures. A background editor change read could remove the Create
   Object trigger and close its menu. Separate reservations allowed New Scene to register without opening. Saving a
   modern Scene could leave no legacy camera field, which made the Assets refresh parse the scene as a prefab. The
   revised flows preserve menu ownership, reserve creation with activation, and respect registered scene paths during
   asset migration.
3. Narrow desktop and accessibility review covered 640, 760, 1080, and 1440 CSS pixels, keyboard and mouse input, draft
   and file confirmation, and original per-project layout restoration.
4. Native verification used the packaged WebView and the Vulkan screenshot layer. The depth fixture confirmed fully
   occluded geometry changes zero output pixels and grid lines preserve mesh interior pixels. Native mouse messages
   verified selection readback, one-axis drag, and one-step Undo. This injection tests the Editor window procedure
   without using physical mouse movement.

Evidence and commands are under apps/editor-e2e and the D-drive target/editor-workspace-qa folders. The scope is the
Windows editor checkout and packaged sample projects.

The complete Windows editor host suite passed 157 tests with one ignored. The most recent full Angular suite passed 848
tests after the picker, Inspector, Timeline, Assets and Prop changes. The D-only installer build generated both a
portable Editor and its optional-dashboard NSIS setup. The packaged export E2E verifies the player and Cinder Oath
soundtrack by hash. A separate packaged run opened a disposable copy of the standalone Hollow Maze and found all six
game-used files, including its sky panorama in Play.

A first sustained trial recorded 63 complete two-scene cycles before one scene was accepted while native presentation
stalled. The attempt had insufficient runtime status detail to prove the cause. A compressed native recheck performed
112 exact presentations without reproducing it. The maintained sustained test now records native viewport and browser
state if it stalls, verifies the exact rendered scene ID and revision, and adds repeated animation preview. The final
long run remains pending.

A second New Scene edge case was reproduced when opening the dialog before the Vulkan viewport reports its generation.
The startup dialog hides the renderer. Creation will instead use a direct trusted native workspace-scope read before the
generation-guarded write in the same editor action reservation.

### Packaged verification

The Windows candidate at D:/Builds/editor/Authoring Release 2 includes native startup scope for both New Scene and
primitive creation. The primitive defect reproduced as a visible Create menu with Plane, Cube, Sphere, and Capsule
missing on two of twelve earlier starts. Removing the renderer dependency retained native revision and
project-generation checks. The final portable package completed four separate 10-case desktop test passes. The final
Angular suite passed 855 tests and the native Editor host passed 157 with one ignored. The package script also confirmed
that the production Angular entry is embedded in the executable and verified the packaged resources by hash.

The depth screenshots validate surface occlusion while preserving visible edges. A staged Windows minimize/restore trial
accepted an alternate authored scene while the native viewport was suspended, then drew that exact scene revision after
restore. The 455×294 backbuffer resized to 695×469, with foreground focus unchanged. Neither trial attributes the
earlier isolated presentation timeout.

### Completed sustained verification

The five-hour review window included 3:27:33 of uninterrupted automated Windows testing on the final portable package.
It completed 1038 authoring cycles and 2076 exact native scene presentations at four window sizes, with no recurrence of
the earlier timeout. The median switch took 531 ms and the 95th percentile took 553 ms in the Cinder Oath fixture. The
sampled Editor process working set reached 168.9 MiB, excluding WebView and GPU processes. The raw log is in
target/editor-workspace-qa/authoring-final-sustained/authoring-soak-n5024V/cycles.jsonl.

The final x64 standalone export started its real player and reported `GAME_STARTUP_SMOKE_OK mode=player`. The
detached-viewport case created a Cube and opened a new scene without the native surface. Focused Win32 checks acquired
and committed each visible Move, Rotate, and Scale handle, with one Undo per drag. Synthetic off-foreground Rotate and
Scale input verified commit and Undo. Live drag preview for those two tools was outside that validation. The NSIS
installer was built and its matching portable package was exercised. The installer was left unapplied to the user's
Windows profile.

### Editor Back and right-click creation · 2026-11-26

The Windows Editor on main (base cc0e6b9) now keeps navigation history for Assets folders, workspace views, and scene
switches in the open project. Scene changes retain draft review, and Assets has its own Back, Forward, and Up controls.
Project Setup replaces the desktop route on entry to the editor. The packaged cold creation check reproduced the setup
redirect on Authoring Release 2 and verified the replacement route.

Short native Scene right-clicks open Workspace actions at the pointer. Primitive creation uses the snapped work-plane
point. Right-drag still controls the camera. Empty workspace chrome also offers Create Object, New Scene, and Build
Game. A startup trace captured an enabled Empty Object choice dropped while the Input Actions catalog was loading.
Catalog lists now use the guarded read path shared by Animator and Controls Graph, while edits remain on the native
command queue.

The Angular suite passed 864 tests. The native Windows host suite passed 160 tests with one ignored. The final portable
package in D:/Builds/editor/Editor Navigation and Context 2 passed all 15 desktop cases and 28 repeated cold-start
object-creation trials. With the Input Actions response deliberately held, the previous package disabled Empty Object
and the final package created it while the response was still pending. The final installer was built, and desktop
verification used its matching portable Editor. Logs are under target/editor-workspace-qa in
navigation-fixed-desktop.log, cold-menu-fixed.log, and held-input-catalog-before.log and held-input-catalog-after.log.


## Agent-first Editor roadmap

Designed on 2026-11-29 in the local main worktree based on 18b6c51. The
[20 milestones](../roadmaps/editor-agent-first-269-288.md) cover a faster workspace, grounded Agent intent,
preview and approval, Play checks, and export. The design reuses the scoped Inspector references, local Agent worker,
typed Editor commands, viewport, and Windows acceptance harness.

The first implementation adds the workspace action row and compact layouts, scene-aware Assets, selection context in
the Inspector and Agent, and reviewed Agent edits for rename, move, and point light. Approval uses one native scene
transaction. First Playable installs an editable key-and-door starter from built-in assets, with a Game UI document and
a playable standalone export. This slice includes the existing HUD schema, Editor, and Player pieces needed by the
starter.

The working-checkout Angular suite passed 911 tests. The isolated commit's Angular suite passed 892 tests and its
production bundle check passed. Native tests exercised proposal rejection, preview, approval, Undo, and the starter's
key pickup, gate crossing, and restart. The Windows installer and portable Editor were built under
`D:/Builds/editor/Editor Agent First - Verified`. The portable desktop checks passed for compact selection and
parenting, menu visibility, HUD editing, and the First Playable journey through standalone startup. Evidence is in
`D:/Builds/qa/Editor Agent First`. The creation timings measure one fixture and one run. Broader proposals, visual
alternatives, repeatable Play replay, and the multi-fixture and human acceptance checks remain in the roadmap.

## Castle Play revision and Dashboard GPU metrics

The November 30, 2026 installed Castle Offense session entered Play at revision 1. Native Pause and Resume changed
the revision to 5 without notifying Angular. The next toolbar command sent revision 1 and got a conflict.
The native Game UI now publishes the same change receipt and journal wake as other Editor edits. Source and
test changes are local.
Reproduced the exact expected-1/current-5 conflict on the old portable Editor with native Pause and Resume clicks. The
same commands succeeded on the rebuilt Editor and the first toolbar Stop returned to Edit at revision 6.

The older release also emitted application logs with no Vulkan metrics unless tracking was explicitly enabled.
Desktop Vulkan sessions now publish frame and allocation totals by default. The Dashboard follows the active
session and shows an unavailable timestamp as such. Detailed resource inventory remains available with
ENGINE_METRICS=1 and collection can be disabled with ENGINE_METRICS=0. The live packaged Dashboard showed
12 draws, 4,151 triangles, and 12.23 MiB of allocations from the test Editor. The 17 Dashboard tests, 90 focused
Rust checks, and standalone Player modes passed.

The rebuilt Windows Editor and installer are under D:/Builds/editor/Editor Castle and Metrics. The portable
build rendered Greatwood in default Scene Perspective and entered native Play with E03 loaded. The retained
Castle and Greatwood exports passed their startup smoke. A specific reported clipping location was not observed
in the startup tests. QA is under D:/Builds/qa/Editor Castle and Metrics, D:/Builds/qa/Castle Revision,
and D:/Builds/qa/Dashboard GPU.

On November 30 the Desktop and Start-menu shortcuts still launched the November 29 installed Editor.
The user's session log recorded Play starting at revision 14 and the native viewport stopping it at 16.
On a disposable Castle copy, activating native Pause and the original Quit reproduced the exact conflict
on the next toolbar click. The test added a centered Pause button to the copied HUD to exercise native
input without relying on foreground keyboard focus.

The installed Editor executable now matches the verified Castle and Metrics portable build (SHA-256
`9c7db27fa9b7d80c295ff3b7564000a4cb3bc0c2a640a615021638ca90b12ab9`). The previous executable
is backed up beside it. Repeating the test on the actual shortcut target returned the toolbar to Play
at revision 16. The first Play and Stop clicks succeeded at 17 and 18. Hashes of the original Castle scene,
manifest, catalog, HUD, pause menu and draft recovery file matched before and after testing.

## November 30 Editor and Tauri review hotfix

Implemented the eight review fixes in the local `main` worktree based on `5c8b8c1`. The Hierarchy measures
its rendered height after creation feedback. Problems and Find Usages show the requested dock. Create keeps
the visible Hierarchy on compact layouts. Save Scene tracks the active scene, and the toolbar displays save
conflicts when the Inspector is hidden. Escape returns Scene keyboard focus after menu dismissal. Unexpected
mouse capture loss rolls back the drag, and the Layout popover allows Play to continue. Surface Snap uses
retained static mesh vertices for contact and uses bounds when that geometry is unavailable.

The portable build is at `D:/Builds/Game Engine/Hotfix-20261130-Editor-Review/Editor`. Eight packaged Windows
checks passed in disposable Cinder Oath projects, including angled mesh contact and Undo, save scope and a
real disk conflict, the timed intro with Layout open, and Escape followed by E in the native Scene. The
focused Angular suites passed 259 tests, the native Editor library passed 179 tests with one ignored, and
the renderer picking suite passed four tests. Evidence is under `D:/Builds/Game Engine Hotfix QA`.

### Installer and light guides

The November 30 installer follow-up adds selection guides in Scene Edit. Point lights show their configured
range and directional lights show their aim. The guides follow parent transforms and the light's enabled and
active state. All 87 focused native viewport tests passed, including the two guide tests.

The installer and portable Editor are under `D:/Builds/Game Engine/Hotfix-20261130-Light-Guides`. The previous
per-user installation and its shortcuts are backed up in `Previous installation` next to setup. The updated
Start menu target matches the portable Editor after accounting for Tauri's NSIS bundle marker. The player,
sample, Agent resources, and optional Dashboard matched the packaged files. Five desktop regressions passed
against that shortcut's target on disposable project copies. The user confirmed the manual transform workflow.
An unrelated Windows Firewall prompt for Unreal Insights blocked the independent foreground repeat.

## December 1 Agent context and MCP connection

The Agent drawer now puts the question and current context first. It shows the selected or pinned object,
an asset reference, or Engine help. Draft Edit stays available and question options start collapsed. The
external connection panel can copy the local client configuration after native consent.

External MCP now advertises six read tools. `editor.context` uses the current authored Scene selection
when available and returns cited offline engine help when it is empty. `knowledge.search` explicitly queries
the same bundled help as the built-in Agent. `scenes.list` and `scene.find_objects` add scene and object
discovery. The existing `editor.inspect` and `assets.query` calls still work. The read grant is revocable,
expires after ten minutes, and belongs to one workspace generation. Project documents outside the existing
metadata and selection scope are outside this connection.

Focused checks passed 77 Angular tests, 19 shared Agent and worker tests, and five native MCP host tests
using a separately built worker. Proposed scene edits still use the built-in Editor review and Undo flow.
The portable build is at `D:/Builds/Game Engine/Agent-MCP-Context-20261201/Editor`. Two packaged desktop
cases verified help with no selection, the next question capturing the selected object, and the existing
reviewed change, Undo, Play check, and export workflow. The full native Editor library passed 183 tests,
with one ignored. The live native consent dialog has separate Angular and host test coverage.

## December 1 Agent RAG and answer drawer

Implemented in the local `main` worktree based on `5c8b8c1`. The acceptance checks cover answers with
and without a selection, source citations, project scope, and the existing reviewed edit flow.

1. Added a shared versioned source manifest for offline indexing and Windows packaging.
2. Expanded the bundled corpus from four to ten Editor guides, including viewport tools, scene storage,
   project setup, game UI, input and camera, and graphics and assets.
3. Reused unchanged index chunks by source path and content hash. Edits and renames refresh citations.
   Markdown fenced examples retain their section boundaries.
4. Improved ranking for natural questions with heading and phrase scoring, Editor aliases, and
   duplicate removal. Common authoring questions have ranked-answer regression coverage.
5. Made the built-in Agent search the user's wording directly. If the question produces zero hits
   with an object selected, retrieval can use the focused or enabled component types.
6. Added active-project notes. Place UTF-8 `agent-knowledge.md` beside `project.json` and ask about its
   contents. The internal worker indexes the two approved project files and the packaged Engine corpus.
   External MCP searches the Engine corpus.
7. Added captured object details to the answer event, including local transforms and component
   summaries. The request protocol now validates both the project revision and Edit state.
8. Grounded optional local model output in numbered citations and captured state. Queries without
   evidence return a clear empty result without calling the model.
9. Simplified the drawer. Offline answers show the first excerpt, with expandable sources and
   observed object details. Question options and Draft Edit remain available.
10. Built the Windows portable Editor and added packaged regressions for the Agent and editing workflow.

The portable release is at `D:/Builds/Game Engine/Agent-RAG-20261201/Editor`. Its executable SHA-256
is `2f2e55f53baefc688de357a885724ba1a83be87f37c3682a53db82e122436bd3`.
The packaged Agent case passed for offline help, a novel query with no hits, project note discovery,
and captured Knight values with unchanged authoring revisions. First Playable passed Draft Edit review,
Undo, Play, and export in a separate disposable Cinder Oath copy.

The focused Angular suite passed 79 tests. The offline shared Agent and worker suites passed 27 tests,
and strict Clippy passed. The native Editor suite passed 183 tests with one ignored. It used the actual
portable worker for MCP and request cancellation checks. The local model transport used a simulated
Ollama endpoint in tests. Generation quality with a live local model remains unverified.

### December 1 external client guide

The [Editor MCP connection guide](../../docs/editor-mcp-clients.md) covers local Codex, Claude, Cursor,
and Gemini clients, including setup examples and grant renewal. It is linked from the Editor Workspace
and Windows quickstart. The docs site built 30 pages, all eight site tests passed, and all five native MCP
host tests passed against the packaged worker. Client steps were reviewed against official documentation.
Live connections from the individual clients remain unverified.

### December 7 recent projects

The Windows startup launcher can reopen the most recently opened project in one click. Its existing Recent
projects page still shows up to ten entries, newest first. The Editor File menu now offers the same shortcut
and an Open Recent list that shows paths to distinguish projects with the same name. Both actions use the
existing open-project path and leave workspace review, discard confirmation, and revision checks in place.

The change is local over `390ebe6`. The production Angular build and all 49 focused tests passed, covering
recent history, startup, File menu, Editor header, and workspace review. This check did not launch a packaged
Windows Editor.

### December 11 Scene camera input

The Windows Scene viewport reads held movement keys and either Shift on entry to right-button Fly
or Walk (Shift+Backquote). It advances the camera on the first directional input and uses a separate
frame deadline for held movement. Shift boosts an active direction. Native focus loss clears
held keys, and a plain right-click still opens the Scene context menu.

The fix is local on `main` over `390ebe6`. It touches the native viewport worker, Scene
navigation input, and their regression tests. All 110 Rust viewport tests passed. A disposable
Windows build also passed native picking, transform and undo, Scene diagnostics, and hierarchy
visibility checks. The physical flight and menu tests stopped before input because their
Editor window could not acquire foreground focus. Those checks still need an interactive Windows session.

### December 12 foreground keyboard verification

Rebuilt the Windows Editor from the current checkout and opened a disposable Cinder Oath project.
All 110 Rust viewport tests passed again. Windows kept the full-screen game over the test window.
The desktop automation was stopped with Escape before it sent any keyboard input to the Editor.
The interactive first-press and Shift checks remain pending.

### December 12 Scene refresh and second foreground attempt

The replacement Windows Editor opened a disposable Cinder Oath project and captured the Scene
viewport trace. Another full-screen app remained in front and Escape stopped desktop automation.
The trace contains zero key-down or key-up events, so physical first-press and Shift verification
is still pending.

Scene Fly and Walk now use the active monitor's refresh rate when it exceeds 60 Hz. The first
movement step and first relative-mouse update are eligible immediately. Play simulation and
non-flight interactions retain their existing timing. All 111 viewport tests passed, including
the 120 Hz camera pacing regression. Three native viewport smoke cases passed for picking and
transform undo, surface diagnostics, and visibility. No input-to-display latency was measured.

### December 12 foreground Scene Walk verification

The disposable Editor reached foreground with the Cinder Oath Scene visible. Windows keyboard
input entered Walk with Shift+Backquote. A W tap changed the camera by 0.08333 scene units on its
first non-repeat key-down. The first shifted W tap moved 0.25000 units, and the first W tap after
Shift was released returned to 0.08333. The Scene update was already available at each key-down's
native input event. This verifies first-press translation and boost on the foreground path.
The measurements are camera displacement and event ordering, not input-to-display timing.
