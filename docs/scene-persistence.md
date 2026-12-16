# Scene data, save, and reload

Scene documents are owned by engine-core and exposed through runtime adapters. Current authoring retains multiple drafts
under project schema 1. Scenes also use schema 1. Read [project lifecycle](project-lifecycle.md) for scene IDs,
project opening, per-scene dirty state, Save As, register, reload policies and catalog-wide build checks. Native visual
acceptance remains separate.

## Scene schema and persistent identity

Current saves use version **1**, retaining entity keys/bindings/transforms/camera, optional parent keys and scene
lights.
The scene format supports an optional `camera.orbit` definition. Its target is a persistent entity key. The arm's authored
distance limits, pivot offset, response times, probe radius and obstruction mask survive save/reopen. Play keeps
the changing eye position, current blocker and recovery progress in runtime state. A camera can use fixed, follow,
orbit or first-person behavior. [Orbit camera obstruction](timing-input-camera.md#orbit-camera-obstruction).

**Game Camera…** edits one complete definition. Preview samples live in an edit-only native session. Apply uses the
existing scene revision and undo history, and Save All persists the accepted
defaults. [Camera setup](timing-input-camera.md#orbit-camera-obstruction).

The optional `environment.post_process` object stores [scene post-processing](graphics-and-assets.md#scene-post-processing).
With Manual or Adaptive exposure, `{"saturation":0}` turns unmasked world pixels grayscale.
[Local saturation masks](graphics-and-assets.md#local-saturation-masks) are material parameters.
The sphere center comes from the owner's transform. Omitted post-processing fields
inherit neutral defaults. The other keys are `contrast`, `tint` (three RGB multipliers), `vignette`,
`bloom_intensity` and `bloom_threshold`. Unknown keys, nonfinite numbers and out-of-range values
fail validation. Changing only the threshold leaves bloom inactive. The editor command
`{"type":"set_scene_post_process","post_process":null}` removes the profile in one undoable edit.

Each stored object requires a `key`, `name`, `transform`, and `components` array. A transform-only node can
use an empty array. Mesh rendering, material overrides, colliders and native behaviors use typed component
records. Names are labels. Keys provide document identity. Runtime EntityIds and GPU handles stay in memory.

For a static Mesh Renderer, `components[].data.material.binding` can reference a
[shared material](graphics-and-assets.md#shared-material-definitions) by `asset_id`. Its optional
`overrides` map uses the same parameter IDs and typed value format as the definition. Omitting an
override inherits that default. Unknown keys and type mismatches fail resolution.

The separate `components[].data.material.saturation` is an optional finite number from `0` to `1`.
An absent field stays absent on round trip and inherits the resolved binding or `1`. An explicit zero
survives save and reopen and takes precedence over the binding. A State Machine stores its optional
sensor `action` and its `set_material_float` entry action in the Native Behavior definition.
The `parameter` field uses one of the eight [surface parameter IDs](graphics-and-assets.md#surface-parameters).
The entry references the target's persistent entity key and
stores the duration in simulation ticks. Live [material transitions](crates/runtime/README.md#runtime-material-transitions)
belong to the current simulation and never enter the scene file.

For example, this entry in a state's `on_enter` array restores the color of the mesh whose key is
`target` over two seconds at 60 Hz.

```json
{
  "kind": "set_material_float",
  "entity": "target",
  "parameter": "saturation",
  "value": 1,
  "duration_ticks": 120
}
```

The [light action](authoring-objects.md#change-a-light-during-play)
`{"kind":"set_light","entity":"lamp","enabled":true,"intensity":6,"color":[0,1,0]}`
references an existing Light by its owner's key. The scene retains the authored starting light
settings. [Probe and planar reflection settings](graphics-and-assets.md#reflections) live in
material definitions and binding overrides.

The entry `{"kind":"set_surface_height","entity":"floor","height":2.0}` stores an immediate
[solid height change](authoring-objects.md#resize-a-solid-surface-during-play). Its `height`
is the total box height in world units. The runtime transform and rebuilt navigation remain
local to Play.

Use `SceneData::to_json` and `SceneData::from_json` for disk round trips. Direct Serde serialization of
`SceneData` produces the Editor's flat IPC projection. Writing that projection to a scene file can cause
the loader to reject it even when the schema number matches.

Box/Sphere colliders may contain `interaction` with sensor state and unsigned membership/detection masks.
Omitting it gives a blocking collider on layer bit 0 accepting all masks. Missing fields use their defaults.
The writer omits fully default settings. Both filters must match for detection, and sensor pairs do not block movement.
These remain authored component fields, participate in ordinary undo/save/reopen and are separate from editor-only
outline visibility. Sensor edges drive the implemented trigger lifecycle. [Collider reference](scene-editing.md#colliders-and-interaction-settings).

The reader requires schema 1 with explicit bindings and stable entity keys. It never generates
identity or lighting for an earlier scene format. A scene can name a `default_game_camera` or
store a camera record when there is no assigned object. Editor snapshots project the active camera
and object lights into the fields used by the Inspector.

Validation rejects malformed identities/paths, duplicates, missing/cyclic parents, invalid world transforms, non-finite
values, projection errors, and invalid materials/colliders/lights. The ceiling is 32 MiB scene JSON, 100,000 entities
and 16 lights, not a tested real-time scene size. Local TRS remains the format: keep-world reparent can fail when a
required transform contains shear or cannot be safely inverted.

## Authored assets

Authored animation clips use schema 1. Every key has a stable ID, unique within the clip. Timeline edits
preserve those IDs and can add markers. Saving a changed clip changes its digest. Review the Animator
references before exporting. Input Actions schema 1 supports conditional layouts. Feedback cue catalogs
use schema 1 with optional project and scene bus levels. Omitted levels use the mixer defaults.

Asset catalog revisions identify specific content. A schema number alone cannot validate a linked
Prop or an Animator reference. The compiler verifies the pinned content before staging the Player.

## Document history and prefabs

The authoritative Angular path edits CPU SceneData through runtime::editor::EditorSession and expected-revision
commands. It provides multi-key selection, grouped transactions and bounded patch history (128 records / 16 MiB).
Save/reload reject an active transaction; commit/cancel is explicit. Authored content is separate from the temporary
Play copy and saving never implicitly adopts simulated changes.

Flat and nested Props use schema 1 with an `entities` array. Nested sources store placements and pinned
child versions in `composition`. Both preserve bounded entity trees, typed components and explicit external
reference slots. Only flat sources accept a project `gameplay` payload. Copy export detaches external roots. Instantiating
a copy creates new keys and remaps parents as one edit. Linked instances separately retain a
source identity/version and typed overrides with explicit update/revert/unpack. See the
[linked Prop workflow](authoring-objects.md#reuse-a-group-as-a-prop).

A [Prop variant](authoring-objects.md#create-a-prop-variant) also uses schema 1. Its required `base_asset_id`
identifies the base. A file containing both `entities` and `base_asset_id` is invalid. The variant stores property `overrides` and optional `structure` changes
for added children, removed branches and component edits. A removed inherited component keeps its
identity with a null value. Base resolution accepts up to 16 variant levels and 64 MiB across the
chain. Cycles are rejected. The host checks the draft and base versions before saving. Repair
invalid targets in the Prop Workspace before use.

Native SceneEditor delegates authored edits/history to the core session. Scene/EntityId and GPU snapshots remain
resource adapters; transient IDs are not persistent scene/entity identities.

## Load and save APIs

`scene_io::load(path, asset_root, &renderer)` reads/validates JSON, loads models through a new AssetManager, and returns
`LoadedScene { scene, assets, camera, entity_ids, source_schema_version }`. Identical model-path strings share one
Arc<Model> within that load. `entity_ids` follows file order. AssetManager also retains bounded static-scene metadata
and selected-mesh resource snapshots; this is scoped cache reuse, not a global hot-reload system. Static scene import
can traverse glTF hierarchy. Animation remains separate; linked prefab source changes require an explicit reviewed
update rather than automatic live propagation.

`scene_io::save(path, &scene, &camera)` serializes first, creates an exclusive sibling temporary file, writes/syncs/closes it, then renames it over the destination. Failures clean up the temporary file where possible; the previous file is not deliberately deleted before replacement. The parent must exist. This replacement pattern is not a universal crash-durability guarantee or a multi-writer conflict policy.

## Application ownership and packaging

Angular owns editor controls and the chosen game pane. Its service supplies open/execute/save/reload and prefab/import
operations. The current workspace composes those controls and the native pane. The host's EditorWorkspace resolves scoped project paths and
owns CPU session data, while the Windows viewport worker owns render resources.

Source game execution defaults to Development mode with the existing panels/gizmos; installed projects default to
Player. Both use shared core semantics. The Angular editor remains the product UI direction.
See [game modes](apps/game/README.md).

Compiler installation and admin source generation now include validated asset JSON, fixing the earlier missing-scene
packaging omission. Copying is bounded and ordered with link/containment/format checks. Generated compilation, a
successful save, or a hidden smoke run still does not prove installed execution outside the checkout or full user
interaction.

## Checks

```powershell
cargo test -p runtime -p game -p compiler --offline --locked
cargo check -p game --all-targets --offline --locked
cargo run -p game --example scene_io_smoke --offline --locked
```

The native test runner includes `scene_io_smoke`. It opens a hidden Vulkan window and exercises saving and
reopening temporary scene files. Follow [desktop acceptance](testing.md#desktop-and-release-acceptance) to
verify visible editing and installed package execution.
