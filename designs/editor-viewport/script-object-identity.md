# Object IDs and script lookup

Proposed to support object scripts and the [in-game UI editor](in-game-ui-editor.md). The engine already has object IDs
and the dictionary proposed for the manifest. It stores the dictionary in each scene.

## Decision

Keep three concepts visible in the Inspector.

| Concept                   | Example                                 | Lifetime                                                                                                                            |
|---------------------------|-----------------------------------------|-------------------------------------------------------------------------------------------------------------------------------------|
| Display name              | Gate Lever                              | Editable. Names can repeat.                                                                                                         |
| Object ID                 | `castle-gate-lever` or a generated UUID | Existing `EntityKey`. Stable when the object is renamed, moved, or reparented. Copy exposes it and Duplicate allocates another key. |
| Script ID (scene binding) | `main-gate`                             | Optional readable ID within one scene. A scene can intentionally bind the same name to a different object from another scene.       |

Use existing `SceneData.bindings` as the authored source of truth. The existing `RuntimeWorld` hash index already maps
an EntityKey to its live object position in storage. Resolve a scene binding through the scene dictionary and then that
index. For fixed references resolve at instance initialization and cache a generation-checked handle. In native code, a
single explicit ID lookup can use the existing hash index. No full-scene scan or new persistent object index is needed.
Use committed topology, project/scene identity and target generation to invalidate handles. Existing binding resolution
is a small ordered-map lookup plus the indexed entity lookup. If lookup volume ever justifies an in-memory alias cache,
derive it from the same scene
data. [Scene schema](../../crates/engine-core/src/scene_data.rs) · [Indexed world](../../crates/engine-core/src/world.rs) · [Live handle validation](../../crates/engine-core/src/runtime_lifecycle.rs)

The manifest remains useful for a deliberately project-wide **role**, such as a default player or HUD, and already owns
scene selection. A global `id → object_id` copy would need scene qualification and synchronization after deleting,
duplicating, or streaming an object. If a concrete cross-scene use case comes up, store an explicit reference such as
`{scene_id, entity}`. A reference to a scene that is currently unloaded reports unavailable until gameplay loads that
scene.

### Script workflow

1. Select an object. In **Inspector → Identity**, copy the Object ID or add a **Script ID**. The picker searches names,
   IDs, and scene bindings. Use the same editor command and revision handling as current Scene Bindings. If a name is
   already assigned, name the assigned object and provide an explicit reassign operation. In its first release, the
   Inspector may add and remove aliases for the selected object and point to the existing scene binding list.
2. On a script, select a declared reference and choose **Object**, **Scene Binding**, or **Local Player** when
   supported. Choosing an object by its alias in the picker still stores its stable EntityKey. Choosing Scene Binding
   stores a role that resolves independently in each scene. Local Player follows possession and belongs to the UI/play
   session. One player shouldn't accidentally inherit an alias to a previous controller.
3. In the sandboxed Rust asset, resolve the named reference through the SDK and read permitted values. A missing
   optional target is `None`. Required targets fail preflight with scene, owner, and field information. A temporarily
   unavailable source during Play shows a fallback. Cross-object writes need separately declared, purpose-specific
   actions.

Example scene data and script settings. The `scene_binding` variant is proposed. The `entity` variant already exists.

~~~json
{
  "bindings": { "main-gate": "castle-gate-lever" }
}
~~~

~~~json
{
  "references": {
    "gate": { "scene_binding": "main-gate" },
    "fixed_gate": { "entity": "castle-gate-lever" }
  }
}
~~~

~~~rust
// The host binds only the declared reference slots for this attachment.
if let Some(gate) = context.reference_transform("gate") {
    let gate_position = gate.position;
    // Use this position in project logic.
}
~~~

Start with the existing reference packet and its current transform coordinate convention. Add an explicitly named
world-space field only when needed. Keep object handles internal to the host unless a later script use case genuinely
needs an opaque validated token. The current Wasm packet model already sends a bounded snapshot of declared references.
Resolve aliases on the host, then use the existing SDK accessors. If a script later needs to choose among multiple
declared targets by ID at runtime, add an indexed accessor over those allowed snapshots. Its scope stays the declared
targets for that attachment.

### Lifecycle rules

- An ID belongs to the logical object. A runtime handle additionally belongs to one world instance and one generation.
  Restart, despawn or unload invalidates the handle, even when a new object reuses the authored ID. It never resolves to
  a stale array index. Reading a missing target safely returns absence.
- Script IDs are unique within the scene. Duplicate and prefab instance creation generate stable object keys and remap
  internal references. Prefabs use existing reference slots to address outside objects. Copying a prefab or object does
  not silently claim an alias already used by the scene.
- Bindings authored by scripts and Timeline can share the existing scene namespace. A dynamic role may be rebound by the
  author. Renaming or removing a referenced role must either update known authored references in the same transaction or
  show affected uses before save/export. Script sources declare the reference slot name and the alias assignment is
  asset data. Undo restores the exact mapping.
- Initial authoring targets are the scene's resident objects. Streamed region documents currently exclude scene bindings
  and active scripts. Keep that constraint for the first release. Region-address lookup is a separate decision if a game
  needs it. It would require an explicit region/scope and lifecycle tests for unload and
  readmission. [Region validation](../../crates/engine-core/src/project/world_regions.rs) · [Prefab instantiation](../../crates/engine-core/src/editor/prefab/instantiate.rs)

## Implementation milestones

| Milestone                                           | Implementation and files                                                                                                                                                                                                                                                                                                         | Done when                                                                                                                                                                                                   |
|-----------------------------------------------------|----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------|
| **ID-01 · Identity in Inspector**                   | Add **Object ID / Copy** and **Script IDs** to the existing scene object Inspector in `apps/editor/src/app/modules/editor/workspace/inspector-panel/`. Route alias edits through `SetSceneBinding` in `crates/engine-core/src/command.rs` and `editor/operations.rs`. Reuse `SceneData.bindings`.                                | Rename, reparent, duplicate, delete and undo an object. Original IDs and bindings behave as specified, aliases are searchable, and duplicate alias assignments are deliberate.                              |
| **ID-02 · Indexed native lookup and script picker** | Reuse `RuntimeWorld::entity_index` in `crates/engine-core/src/world.rs` and generation-checked handles in `runtime_lifecycle.rs`. Add lookup through the existing scene binding data and update the script picker under `apps/editor/src/app/modules/editor/workspace/`. Preserve existing serialized `ScriptReference::Entity`. | Find a gate by immutable ID or alias in a large scene. Show via a focused test that lookup uses the world index. The pick survives object rename and reparent. Missing and obsolete handles cannot be read. |
| **ID-03 · Declared late-bound script roles**        | Add `SceneBinding` to `ScriptReference` in `crates/engine-core/src/components/script.rs` and resolve it in `simulation_session/object_scripts.rs`. Update `compiler/src/dependencies/` and Inspector diagnostics for referenced aliases. Reuse the SDK reference slots.                                                          | Assign `main-gate` to different objects in two scenes. Reuse one script with the same reference slot. Verify required/optional missing cases, rebind and undo, plus Editor Play and packaged Player parity. |
| **ID-04 · Prefabs, reload and scale verification**  | Add tests around `editor/prefab/instantiate.rs`, `runtime_lifecycle.rs`, and `compiler/tests/rust_script_package.rs`. Compile a small replay fixture with duplicate instances and a scene change. Measure one-time binding resolution and verify no object scans during fixed updates on the castle-sized fixture.               | Repeated prefab instances get distinct object IDs and correct references. A replaced or restarted target cannot reuse a stale handle. IDs round-trip and old projects export.                               |

### Resources

Godot's [scene-unique nodes](https://docs.godotengine.org/en/stable/tutorials/scripting/scene_unique_nodes.html) show
the advantages of scoped names and cached lookup.
Unity's [GlobalObjectId](https://docs.unity.com/en-us/engine/6000.0/script-reference/unityeditor/globalobjectid) is an
editor API for durable object identity.
Its [GameObject.Find guidance](https://docs.unity.com/en-us/engine/6000.5/script-reference/unityengine/gameobject/find)
explains the cost of repeated name searches. The
engine's [ScriptReference schema](../../crates/engine-core/src/components/script.rs)
and [scene object script context](../../crates/engine-core/src/simulation_session/object_scripts.rs) are the starting
points.
