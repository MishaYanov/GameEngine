# 08. Time of day, weather, and ambient activity

**Status** · Shared simulation, renderer projection, Editor authoring, and packaged weather cues passed. This milestone follows [lighting and exposure](06-lighting-and-exposure.md) and [atmosphere and volumetrics](07-atmosphere-and-volumetrics.md). See the [roadmap](README.md) and [qualification workflow](qualification.md).

## Existing path

The engine already ticks Play and Player through shared GameSession and SimulationSession logic. Scene sequences and particle emitters have their own runtime lifetimes. The authored scene binding `surface_rain` currently names a particle emitter and drives a binary rain input to the wet surface renderer. Sky, lights, and fog are configured using shared scene projection. Those pieces provide the environment inputs for a coordinated profile.

[Game session ownership](../../crates/engine-core/src/game_session.rs) · [Fixed-step execution](../../crates/engine-core/src/simulation_session.rs) · [Existing rain integration](../../crates/engine-core/src/editor/play.rs) · [Particle settings](../../crates/engine-core/src/components/particle_emitter.rs) · [Scene environment projection](../../crates/runtime/src/scene/render.rs)

## Authored and runtime contracts

Store a versioned environment profile and its scene membership in ProjectData. A profile has a stable ID, an explicit list of catalog scene IDs, a duration and starting phase in fixed ticks, and an ordered cyclic sequence of keyframes. Only one profile can contain a given scene. Streamed cells inherit their owning world's active profile. Each profile member has scene-local bindings for an optional directional sun and precipitation emitter. Validate referenced types, finite values, order, and phase range on open, edit, and export. Cap profiles at 32 per project and keys at 64 per profile.

A keyframe carries a sun direction, color and intensity, sky colors and sky exposure, ambient fill, fog density, particle emission scale, and a wet-surface intensity. Reuse existing typed limits for color, sky exposure, light intensity, and fog density. Constrain emission scale and wet intensity to 0–1. Interpolate scalars and linear colors between adjacent keys. Interpolate normalized sun orientations along the shortest rotation. Resolve opposite headings using the cardinal axis least aligned with the starting direction and a fixed axis order for ties. A keyframe can name a cue slot, and each profile member can bind that slot to an existing scene-bound sequence instance. Dispatch the resolved instance once when fixed-tick time crosses the key, using the same sequence request and validation path as authored triggers. An unbound slot contributes no cue in that scene.

The active profile is runtime state owned by GameSession. Pause freezes its clock. Committed play steps advance it, including when the player is idle. A committed scene transition within the same profile carries phase forward. Entering a different profile starts at its authored phase. Restart and restored-game initialization start at the authored phase. A failed, stale, or canceled transition keeps the source profile and phase. An environment snapshot is projected into scene-local runtime values after stepping and supplied to both renderer hosts. Saved scene lights, timelines, and emitter settings remain the author's inputs after Play. Older projects have no profiles and continue using their authored environment and current rain binding.

## Implementation steps

1. Add the project schema, undoable profile editor, and scene-bound reference validation. Use explicit ordered keyframe ticks and expose cycle duration and starting phase with units. Include Timeline references and any authored scene dependencies in normal validation and export.
2. Add a fixed-tick profile clock and bounded evaluator to the shared GameSession path. Attach profile changes to the existing scene preparation and commit transaction. Set the tick-demand flag for a running profile so the environment evolves during idle gameplay. Pass emitter rate and sequence requests through the existing simulation owners without mutating authored component settings.
3. Publish evaluated sun, sky, ambient, and fog values through shared scene synchronization. Feed a continuous rain value to the current surface implementation and apply precipitation scale to the bound runtime emitter. Keep the Editor scene-edit preview paused at an explicitly chosen phase and release it when Play begins or the document changes.
4. Include profile phase and the delivered environment cue results in deterministic replay evidence when a profile exists. Retain prior digest behavior for legacy projects. Initialize native renderer data once per scene change and update only changed environmental inputs during a tick.

## Verification

- Test old manifests, fixed-tick interpolation and wrap, zero movement over active time, and invalid bindings or key order. Capture the environment phase and cue order across pause, restart, same-profile and different-profile transitions, and simulated failure or cancellation.
- Author a two-scene native fixture with a dawn-to-rain sequence, a sheltered dry area, an exposed wet surface, and one ambient cue. Compare the same phase and cue order in Editor Play and an independent Player export.
- Save and reopen the fixture after preview and Play. Verify authored values remain the saved values and that clearing the profile restores the original environment behavior. Check an exported copy can validate and resolve its cue and emitter references with the source project unavailable.
- Record profile evaluation time and changes delivered per tick under idle and moving loads. Check that steady-state environmental updates reuse buffers and that the existing particle budget holds at peak authored rain.
