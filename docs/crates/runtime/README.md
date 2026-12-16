# Shared runtime and editor logic

Source: `crates/runtime`. CPU documents, commands and simulation live in engine-core and are re-exported here. Runtime
supplies shared asset/model/GPU-scene adapters and GraphicsProbe; Angular owns presentation and bindings.

## EditorSession: the Angular domain boundary

`runtime::editor::EditorSession` owns schema-1 authored/saved scene data, persistent-key multi-selection, snapping, a temporary
Play copy, revisions, transactions, and bounded patch history. `execute(EditorCommandRequest)` validates
expected_revision and returns an authoritative bridge snapshot. `CommandFactory::capabilities()` advertises
intent/categories/undoability/Play availability without assigning physical keys.

Operations cover camera frame/orbit/pan/dolly, local/world/group transforms, hierarchy parenting, identity-preserving
edits, copied and linked prefab operations, typed component changes, tint/light/collider changes, undo/redo and Play input/pause. `tick` uses a bounded
fixed step and updates scene_revision without turning every rendered frame into a command revision conflict. Saving uses
authored content and rejects an uncommitted transaction.

The CPU history is capped at 128 records / 16 MiB, selection at 4096. Atomic validation/error behavior matters as much
as nominal command success. This is separate from the older GPU SceneEditor history; do not reuse one session's
transient IDs in another.

## Project documents

Project schema 1 supports SceneCatalog/SceneId, startup_scene_id and scene-scoped behavior entries, and shared
behavior definitions. The loader requires the current manifest layout. Core
EditorSession
retains active/inactive drafts, per-scene saved baselines and scene-aware history; EngineBuilder::with_scenes prepares
all documents. Editor protocol 2 snapshots expose the catalog and dirty states.
See [project lifecycle](../../project-lifecycle.md) for caps, commands, version rejection, host paths and save/reload
semantics.

## Simulation scene context

`runtime::simulation_session` re-exports the CPU simulation API. `SimulationSession::new` and `with_factory` select the
project's startup scene. Use `with_factory_for_scene(project, scene_id, document, factory)` to construct a session for
another catalog scene. `scene_id()` reports that running scene; `project()` retains the original startup setting and
other project configuration. The selected scene document is validated before the factory is called.

Custom factories must implement the explicit scene argument:

```rust
pub trait GameModuleFactory: Send + Sync {
	fn create(
		&self,
		project: &ProjectData,
		scene_id: &SceneId,
	) -> Result<Box<dyn GameModule>, String>;
}
```

`ConfiguredBehaviorFactory` checks catalog membership and resolves inline/shared settings for the supplied ID.
Movement-input
validation uses the session's running scene ID as well. Editor Play supplies its active scene explicitly, so playing a
nonstartup scene does not repurpose the project's launch setting. Scene identity remains fixed for that simulation
session; [project lifecycle](../../project-lifecycle.md#editor-play-and-simulation-scene-identity) describes the
authoring
and startup distinction.

`SimulationSession::new` uses configured behaviors and rejects manifests with an explicit gameplay module. Hosts
that support native modules resolve a factory and construct a `GameSession` so the factory supplies the scene module
and initial typed progress. See [gameplay module selection](../../project-lifecycle.md#gameplay-module-selection).

Editor Play now owns a `GameSession` containing the active SimulationSession. `prepare_play_scene` and
`commit_play_scene` allow explicit replacement with a validated candidate identified by session owner and generation.
Preparation leaves the active simulation installed. Commit preserves current pause state and clears movement.
Editor commits advance the render scene revision while preserving the authored command revision.
The native SceneEditor adapter also resets its movement target, selection and retained resource
snapshots, and suppresses held input until release. Its caller must finish GPU work and prepare a matching rendered
scene before committing. The [Player transition path](../../apps/game/README.md#player-scene-switching) follows this
ordering. The Tauri viewport also stages GPU resources before commit. Headless Play prepares and commits the CPU
destination. A runtime transition preserves authored data and discards the outgoing simulation world.

## Runtime material transitions

For [shared definitions](../../graphics-and-assets.md#shared-material-definitions), supply
`EngineBuilder::material_resolver` with a closure that calls `bridge::material_asset::prepare_scene`
for the project's asset root. The resolver returns a `MaterialLibrary` keyed by catalog UUID.
An entity with a binding needs a prepared definition before its transition can start. The first
sample uses the resolved value for the requested parameter, including any overrides on that mesh.

The [State Machine workflow](../../authoring-objects.md#animate-saturation-on-one-object) targets a
static Mesh Renderer by entity key. Native gameplay can submit the same operation through
`ActionWriter::set_material_float(target, MaterialFloat::Saturation, value, duration_ticks)`.
Use a live `RuntimeEntityHandle` from the current simulation. Values must be finite and within
the [range for that parameter](../../graphics-and-assets.md#surface-parameters). Durations must
be in `0..=1_000_000` ticks. Hidden static meshes are valid targets. Entities with
Animation, Animator, Terrain Tile or Water Surface components are ineligible.

`SimulationAction::SetMaterial` preserves the authored saturation during tint edits. A
`SetMaterialFloat` action stages a separate override for each channel. For example,
`MaterialFloat::Dissolve` can run alongside `MaterialFloat::EmissionIntensity` on the same mesh.
The simulation checks the handle's world and
generation before accepting the write. Zero duration snaps to the requested value. A positive duration
interpolates from the value sampled at the action tick. Repeating a timed request for the same target
value keeps the original deadline. Retargeting starts from the current sample. Pause stops progression,
and rejection of a tick batch leaves the previous transition intact.

`SimulationSession::materials()` exposes a shared, read-only snapshot of committed overrides by entity
key. While the same keys animate, the simulation can reuse two snapshots. Keeping old frames alive
can force a copy on write. `TickOutcome::materials_changed` signals a redraw even when no entity
document changed. The native viewport and Player use `Scene::synchronize_materials` to replace the
snapshot. Each visible mesh part and level of detail uses the first available value for each channel
in this order — live transition, local mesh setting (saturation only), binding override, definition
default, then the channel's neutral value. A despawn
or region removal retires its entries. Restart and scene replacement start fresh, and Stop clears
the overlay. [Replay checks](../../testing.md#runtime-material-checks) cover the CPU state separately
from GPU output.

## Material effect variants

`MaterialDefinition::resolve_surface` applies binding overrides and compiles a
[shader graph](../../graphics-and-assets.md#shader-graph-format) or
[JSON effect](../../graphics-and-assets.md#material-effects) against the resolved values.
Both sources produce the same register format. Graph compilation follows output dependencies
and expands each subgraph call with the supplied argument type.
Each fresh scene has eight slots for distinct bound programs. Identical compiled words share a
slot across meshes. An override of a referenced parameter can produce a new variant. A binding
edit that exceeds the limit fails during scene preparation. Reset the differing override or
reuse an existing value before retrying.

The renderer reserves slot zero for an unbound surface. Each bound slot holds a header and up
to 16 instructions. Transform changes and animated surface controls reuse the compiled program.

## Light output

Use `ActionWriter::set_light(entity, enabled, intensity, color)` with the `EntityKey` of an active
object carrying a Light. The [State Machine action](../../authoring-objects.md#change-a-light-during-play)
uses the same linear RGB and intensity limits. A changed output sets `lights_changed`. Switching
the selected local shadow caster off or on also sets `environment_changed`. A rejected tick batch
restores both the previous light output and shadow selection.

## Surface height changes

Call `ActionWriter::set_surface_height(target, height)` with a live `RuntimeEntityHandle` for an
[eligible solid](../../authoring-objects.md#resize-a-solid-surface-during-play). The action sets
the total box height in world units on the action tick. It adjusts Y scale and position together,
preserving the lower face even when the box has an offset. Collision and trigger queries update
with the transform.

An affected navigation cell must fit entirely within the box footprint, have a flat floor at the
old top and leave the new top below its ceiling. The runtime rebuilds affected navigation and
invalidates follower routes. Incompatible cells, exceeded work budgets or a later failure in the
same tick batch leave the committed transform and navigation unchanged.

## Environment time

Call `ActionWriter::set_environment_scale(500)` for half speed. State Machine actions and Timeline
cues use `{"kind":"set_environment_scale","scale_milli":500}`. The valid range is `0..=1000`.
Each fixed step advances the clock at its previous speed before applying actions. The new speed
takes effect on the next step. A rejected batch leaves the committed clock unchanged.

`SimulationSession::environment_clock()` accumulates thousandths of a tick. A hold at zero
retains the fractional remainder. Whole ticks advance the profile, its precipitation and
[participating components](../../graphics-and-assets.md#environment-time). Surface weather uses
`elapsed_seconds(fixed_hz)`, which includes the fraction. Gameplay, camera movement, Timelines
and material transitions continue on simulation time.

Moving between scenes with the same active profile carries the clock and phase forward. A fresh
session starts at full speed. Replay state includes `native_components.environment_clock` when
the speed differs from `1000` or the whole tick count differs from the simulation tick.

## Game progress

`game_progress` is re-exported from engine-core. `GameSession` owns one game-defined progress value for a run, separate
from authored documents and the active simulation world. Ordinary scene replacement preserves its latest value;
New Game resets it and invalidates old prepared scenes. Starting or stopping editor Play creates or drops a run.
Modules may return a read-only objective, detail, score and completion status. The viewport carries that status
with Play session and run identity, and Angular shows it beside Game. Progress is retained in memory for the run.

Implement `GameProgress` with an independent `Clone`, equality, validation, owned-byte accounting and an action type.
`ProgressState` exposes typed read-only `ProgressView::get` and a revision; changes pass through `ProgressAction` and
`apply_batch`, cloning a candidate only when an action is attempted. A rejected action/type/validation/budget leaves
the committed value unchanged. Changed commits advance the revision once; no-op candidates leave it alone. Limits are
64 KiB of reported retained progress, 4 KiB per action and 64 actions per batch/tick. Native game code supplies those
counts and must avoid external side effects in clone/validation/application; this is a trusted native contract, not
a sandbox or an independently measured heap quota.

`GameModuleFactory::create_progress` defaults to empty progress. `GameModule::needs_tick_with_progress` and
`plan_with_progress(GameplayContext, ActionWriter)` default to their earlier methods, preserving existing factories.
The context exposes world, input, fixed-step duration and a read-only progress view. Emit typed changes with
`ActionWriter::push_progress`. `GameSession::tick` runs world and progress actions together; later catch-up steps see
the candidate progress. A failed tick discards progress, restores touched world transforms through the failure path,
pauses simulation and clears movement. `TickOutcome` reports progress_changed/progress_revision separately from scene
changes. Modules can emit `SimulationAction::RequestScene` in the same action batch. That outcome hands a fresh
accepted destination to the host for staged preparation. Use GameSession's tick/needs_tick APIs when progress matters;
standalone SimulationSession methods supply an empty progress value.

Factories can override `create_prepared(PreparedModuleConfig)` to reuse engine-validated scene identity and resolved
behaviors; its default delegates to `create`. `ValidatedScene` similarly borrows an immutable validated document so
downstream consumers can avoid repeating full validation without accepting arbitrary unchecked scenes.

## Synchronization and allocation reuse

EditorSession caches immutable retained-document costs, history scene-ID membership and lightweight state comparisons.
Selected transform/light/entity edits avoid redundant resolution/validation and stage replacements before mutating
authored state. Structural operations keep full validation/fallback paths. These changes preserve budgets, undo,
dirty-state and atomic-error contracts; they do not remove all document copies or establish measured latency gains.

`Scene::synchronize_authored(validated_document, changes)` applies a complete dirty set from the same authored revision,
updating changed metadata/transforms and affected descendant matrices. Parent/asset/topology changes return false for
full synchronization. Lost events or document replacement require full resync; a partial dirty set is not a valid
caller contract. The host uses this path for compatible Edit changes and `synchronize_world` for Play changes.

AssetManager batches missing model primitives/textures within renderer upload limits and caches imported source
snapshots (up to four sources/256 MiB). It prepares only images used by the requested mesh, retains shared image bytes
and preserves cached accounting on failed preparation. Pruning keeps sources required by live models or externally
retained hierarchy metadata and reconciles source/metadata totals. This is scoped reuse, not file hot reload.
Logical GPU accounting still counts externally retained allocations until release. `GizmoPose::from_scene`
uses the entity's world position and parent transform; parent-aware segments/hit testing/drags convert the resulting
world gesture back into local authored transforms. The native tools now use this path for parented objects.

The simulation caches distinct resolved controlled-movement entity keys for its selected scene at construction.
`controlled_targets()` exposes that fixed list; `EditorSession::play_controlled_targets()` and the GPU SceneEditor
adapter expose it while Play is active. `set_controlled_input` supplies normalized movement to all those targets;
`set_input` requires an individual target on that list. SceneEditor also provides `set_play_input` and
`set_entity_play_input` adapters. These helpers preserve the existing input-transition clock reset behavior.

## Collider interactions

`scene_data::{ColliderData, ColliderInteraction}` re-exports the extracted core collider module. Box/Sphere retain
local dimensions/offset and accept optional interaction settings: sensor false, layers 1 and mask u32::MAX by default.
Cached and stateless overlap/movement paths use the same symmetric pair filter. Either sensor disables blocking for
that pair while leaving eligible overlaps detectable; `Contact.sensor` classifies sensor contacts and defaults false
for legacy input. Metadata-only changes refresh cached interaction records without requiring a geometry rebuild.
Filtered and sensor candidates still count toward collision work budgets. The fixed-step trigger tracker emits
Enter, Stay and Exit events. [Authoring and transform semantics](../../scene-editing.md#colliders-and-interaction-settings).

`MovementTarget::{AllControlled, Entity(key)}` routes normalized movement through `set_targeted_input`. SceneEditor
starts Play with `AllControlled`; `set_play_input_target(target, input)` validates a selected controlled entity, clears
old movement and suppresses held buttons until release. Replacing the project or starting/stopping Play resets the
target. `set_play_movement_bindings(bindings, input)` likewise clears old movement and suppresses held buttons when
the mapping changes. This is explicit movement routing, not a general possession or player-controller system.

## Physical input and movement profiles

`input::InputState` tracks keyboard and mouse buttons via `InputButton::{Key, Mouse}`. `press`, `release`, `is_held`,
`just_pressed` and `just_released` accept either button type. Repeated presses keep one pressed edge; `end_frame`
clears edges, `suppress_held` prevents held buttons from rearming until release, and `reset` clears all input state.
`Key` identifies physical positions, including named international/media/function keys and platform-tagged
`NativeKeyCode` values for unidentified keys. Mouse buttons include left/right/middle/back/forward and numeric extras.
These types are independent of winit and do not represent typed text, IME input, cursor positions or analog axes.

`input::MovementBindings` provides normalized two-axis held-key input with `WASD` and `ARROWS` presets. Camera movement
uses arrows; SceneEditor's Play input defaults to WASD and accepts a replacement mapping. `InputProfile` serializes
schema version 1 and four keyboard movement bindings as bounded JSON, rejecting unknown fields, unsupported versions
and input over 4 KiB. The native game exposes [profile loading](../../apps/game/README.md#movement-input-profiles).
Mouse support in InputState does not make mouse buttons valid movement-profile keys. General action mapping,
layouts and typed keyboard, pointer and gamepad actions use the shared input path.

## Runtime entity lifecycle

Core lifecycle state tracks world/key/generation handles, spawned-instance ownership, per-component native state,
bounded pending requests and simulation-tick timers. Hosts prepare CPU/native prefab candidates before admission,
stop catch-up at each request boundary, and drain retained steps with `tick(0)` after admission. Despawn, runtime
transition, restart and Stop retire the relevant ownership and resources without changing authored documents.

Use `SimulationSession::scene_entity_handle(scene_id, key)` to resolve a reference in a persistent
world or one of its [additive regions](../../editor-workspace.md#load-a-region-with-gameplay-actions).
It returns `None` when the scene no longer owns a live object at that key. Resolve it again after
the region returns.

Ownership records and their entity/owner/component indexes share one `Arc` across unchanged tick snapshots.
Structural writes use copy-on-write, keeping failed candidates isolated. Indexed queries avoid repeated ownership
scans; spawning and removal still validate/rebuild scene state. This is a source-level optimization, not a measured
frame-time claim. See the [workspace architecture](../../architecture.md).

## Scene and asset modules

| Module                          | Current role                                                                            |
|---------------------------------|-----------------------------------------------------------------------------------------|
| scene_data / scene_io           | Schema-1 parsing and validation, hierarchy/world matrices, bounded CPU/GPU load/save |
| editor/prefab / linked_prefab   | Schema-1 flat and nested Props, variants, copied and linked placements                   |
| assets/scene_import             | Selected static glTF scene traversal and node/mesh metadata                             |
| assets/asset_manager, model     | CPU metadata plus cached selected-mesh GPU resources                                    |
| camera / editor camera commands | View state and validated frame/orbit/pan/dolly intent                                   |
| simulation / collision          | Default 60 Hz bounded steps; conservative overlap/swept movement foundation             |
| bounds / picking / visibility   | World-aware bounds, nearest-box picking, conservative frustum selection                 |

Schema 1 stores transform-only nodes, parents, typed mesh/material, collider and native behavior components, plus up to 16 scene lights.
Full static scene import remains separate from the bounded skinned-animation path added in M9. Morph playback remains
unsupported. Selected roots can use [rigid bodies and hinges](../../scene-editing.md#colliders-and-interaction-settings).
Model resources still contain Vulkan types.

## Legacy and compatibility APIs

Transform and CPU editor/scene types are re-exported from engine-core. Scene/EntityId, ModelInstance, AssetManager and
SceneEditor adapt those documents to Vulkan resources. Native SceneEditor delegates authored edits/history to the core
session; legacy CommandHistory/RobotGame helpers remain compatibility leftovers rather than the normal GameApp pipeline.

`runtime::Engine` now refers to the CPU coordinator. Graphics availability uses `GraphicsProbe::probe_status()`; it
queries physical-device information without retaining a logical device. Do not confuse that status with the embedded
viewport's GPU ownership.

Procedural MeshData constructors (triangle/cube/plane/polygon/sphere/capsule) remain available with generated normals.
See [graphics and assets](../../graphics-and-assets.md). No primitive-specific persistence UI or collision shape is
implied by constructor availability.

## Learning and checks

[Editor commands](../../scene-editing.md) describes the frontend boundary. Run runtime tests offline/locked
and use [testing](../../testing.md) for final evidence. Interactive Angular layout/child-pane acceptance, full
material/physics/import feature support and measured performance remain explicit limits.
