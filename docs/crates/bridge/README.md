# Shared engine contracts

Source: `crates/bridge`. The serializable engine/editor DTOs own no UI layout, native input bindings, scene mutation
or GPU lifecycle. The shared `runtime_prefab::load` adapter additionally performs bounded CPU filesystem/catalog
reads and fingerprint validation for the three hosts; it prepares prefab data without owning GPU resources.

`animation_asset` also provides bounded CPU GLB decoding, catalog/source-pin validation, clip metadata and shared
per-scene immutable bindings. Editor, player, headless and compiler consume the same supported subset. Images are
decoded for the animated material subset; uploading them remains a runtime/renderer responsibility. See the
[GLB asset contract](../../graphics-and-assets.md#gltf-and-glb-static-import).

`material_asset::prepare_scene` reads each shared definition once per scene preparation, checks each
binding and verifies textures named by the defaults or local overrides. A scene without bindings
requires no material catalog. `material_asset::read_definition` returns the checked bytes alongside
the typed definition so [export](../../compiler/README.md) can stage the exact input it validated.

## Editor protocol

`bridge::editor` adds typed command requests, snapshots, capabilities, transforms, snapping, prefab/collision and
viewport status/input DTOs. The host advertises protocol version 2 and scene schema 1. The Angular
adapter accepts scene schema 1. Typed component metadata and per-entity views extend that protocol.
Project manifests use schema 1 with shared and inline behavior definitions. The bridge re-exports
command and snapshot DTOs from engine-core and owns the viewport DTOs. Update the Angular types in
`apps/editor/src/app/core/editor/editor.models.ts` alongside the Rust contracts.

The Angular client checks the State Machine descriptor, including its action list, against
`state-machine.models.ts`. Pair a client that supports `set_material_float` with a matching host.
The scene schema alone cannot tell the client which actions are available. The Inspector submits
the [authored saturation and machine settings](../../scene-persistence.md#scene-schema-and-persistent-identity)
through component edits. Native simulation owns the interpolation between those values.

The native Editor's `editor_list_materials`, `editor_load_material` and `editor_save_material` commands
check the workspace generation and revision. Creating a definition uses a new path. Editing one
requires its asset ID and expected fingerprint. Saving during Play or an open scene transaction
is rejected. Reload a stale definition before retrying.

`editor_migrate_shader_graph` accepts an existing mesh color graph and returns a version 2
[shader graph](../../graphics-and-assets.md#shader-graph-format) for the material draft.
It preserves source positions and creates float nodes for unconnected multiplier values.
The mesh graph stays attached. Saving the material remains a separate operation.

`editor_preview_material_effect` takes the whole material definition as JSON text in `source`
and a finite `seconds` value. It returns a reference RGB image, register types and referenced
parameter types without writing to the scene or catalog. Both the visual graph and JSON effect
use the definition defaults for preview.
Before replacing an asset, `material_asset::validate_replacement` resolves bindings in each
retained working and saved document independently. This catches a replacement that would
exceed the [eight-program limit](../runtime/README.md#material-effect-variants) before publication.

EditorCommandRequest carries expected_revision plus a tagged snake_case EditorCommandDto. A snapshot includes
revision/scene_revision, document, persistent-key selection, mode/paused/dirty, undo/redo availability, transaction
label and snapping settings. Expanded snapshots also carry active_scene_id, project, project_dirty and per-scene
loaded/dirty states. Typed commands add catalog creation/removal/path changes, scene switching and startup selection.
See [project lifecycle](../../project-lifecycle.md) for the required scene catalog, rejection of single-path
manifests, and the save/reload contract.
Command descriptors report categories, undoability and Play availability so UI owners need
not hardcode backend assumptions.

The optional `gameplay_modules` capability catalog defaults to empty for older hosts. Descriptors contain module IDs,
display text, default role descriptors and per-scene overrides. Core defines this generic metadata shape; the shared
gameplay catalog supplies these descriptors to the host. It does not change the module's native-code
execution model or permit arbitrary code loading.

Box/Sphere collider DTOs accept optional `interaction` objects with `sensor`, u32 `layers` and u32 `mask`.
Absent/partial settings default to false/1/u32::MAX, fully default settings serialize omitted, and malformed nested
objects or out-of-range integers fail. `Contact.sensor` defaults false for legacy contact data. Viewport settings
add `colliders` defaulting false, `set_colliders { visible }`, and a separate optional `collider_error` diagnostic.
These view fields never enter authored scenes. [Collider semantics](../../scene-editing.md#colliders-and-interaction-settings).

The optional `incremental_commands` capability defaults to false when absent. Supporting hosts expose
`EditorCommandUpdateDto`, tagged by `kind`: `snapshot` carries a receipt and full snapshot; `delta` carries the receipt,
`EditorStateDto`, changed entity records and optional camera/lights. State excludes document/project copies. Structural,
binding, entity-order and project changes use the full snapshot fallback. The response is captured atomically with
command execution; it is not a later journal query. Angular validates and merges it before publishing accepted state.

Viewport status includes draw/instance/triangle counts and optional asynchronous GPU time with a support flag.
Unsupported/unavailable timing is not zero GPU cost. Native input/status/error events support the Angular game-pane
owner. No shortcuts or mock document state are defined by this transport.

## Engine status compatibility

EngineStatusDto remains camelCase JSON: initialized, renderer, gpuName, vulkanApi. Its naming differs from the
snake_case editor DTO contract; do not blindly rename one to match the other. The status wrapper is separate from
presentation/document editing.

## Checks

```powershell
cargo test -p bridge --locked --offline
```

Serialization and contract tests help keep Rust/TypeScript in agreement; integration and visual acceptance remain
separate. See [Angular editor](../../apps/editor/README.md), [runtime](../runtime/README.md),
and [Editor command flow](../../editor-flow.md).
