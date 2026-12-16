# Game Engine documentation

Start with the [Windows Editor quickstart](windows-editor-quickstart.md) to build the
installer, open an editable project, and export a standalone game. For a development
checkout, follow [setup and usage](usage.md).

## Work in the Editor

- [Play Crossroads](windows-editor-quickstart.md#play-crossroads) to try a complete survival quest,
  [change the quest](editor-workspace.md#configure-an-expedition) and [resume a saved game](apps/game/README.md#save-and-resume-an-expedition).
- [Build a playable project](windows-editor-quickstart.md#start-with-a-game-profile) from a game profile,
  [draw a world](editor-workspace.md#draw-a-world) and [check the player route](editor-workspace.md#run-gameplay-checks).
- [Plan from design tasks](editor-workspace.md#plan-from-a-design-document) or ask an
  [MCP client](editor-mcp-clients.md#plan-and-propose-builder-changes) to prepare changes for review.
- [Editor workspace](editor-workspace.md) explains where to edit objects, assets, controls, and scene settings.
- [Game HUD, pause menus, and object IDs](game-ui-and-object-ids.md) shows how to author screens, bind values, and
  attach widget scripts.
- [Objects, components, and Props](authoring-objects.md) covers Prop variants, rigid bodies, hinges and particle sprites.
- [Edit scenes together](editor-workspace.md#edit-scenes-together) explains object transfers and [runtime region controls](editor-workspace.md#load-a-region-with-gameplay-actions).
- [Bake NPC navigation](editor-workspace.md#bake-npc-navigation-from-collision) derives paths over mesh and terrain slopes.
- [GLB packs](graphics-and-assets.md#import-or-reimport-a-glb-pack) explains model imports and retrying partial reimports.
- [Native scene viewport](viewport-implementation.md) covers camera navigation, transform handles, picking, and rendering ownership.
- [Editor command flow](editor-flow.md) follows requests from Angular through the native host to saved projects and game export.

## Develop the engine

- [Workspace architecture](architecture.md) maps the applications, crates, and boundaries.
- [Editor commands](scene-editing.md) describes validation, transactions, selection, and undo.
- [Project lifecycle](project-lifecycle.md) explains the manifest, multiple scenes, save scopes, and packaging.
- [Scene format](scene-persistence.md) describes schema 1, authored assets, validation, and save/reload behavior.
- [Graphics and assets](graphics-and-assets.md) explains imports, model resources, shaders, and GPU lifetimes.
- [Timing, input, and camera](timing-input-camera.md) explains the fixed step, game input, and camera behavior.
- [Testing and validation](testing.md) explains which tests to run for each subsystem.

## Applications and libraries

- [Angular Editor](apps/editor/README.md) and [desktop Editor host](apps/editor-host/README.md)
- [Native Player](apps/game/README.md) and [Admin Dashboard](apps/admin-dashboard/README.md)
- [Project compiler](compiler/README.md)
- [Bridge](crates/bridge/README.md), [Runtime](crates/runtime/README.md), [Renderer](crates/renderer/README.md), and [Logger](crates/logger/README.md)
- [Documentation site](static-site.md)
