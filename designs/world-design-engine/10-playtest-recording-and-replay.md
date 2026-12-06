# 10 · Playtest recording and replay

**Status** · Native recording and export, exact Editor and Player replay, and revision comparison passed. Requires [01 · Cameras and authoring](01-cameras-and-authoring.md). [Roadmap](README.md) · [Qualification](qualification.md)

## Current engine

The Windows Player can record bounded gameplay input and fixed ticks to a headless replay file. Its route observations currently query a streamed-world focus. Headless handles replay schemas 1–6 and can report named marks. The existing native route fixture compares an exported Player run with Editor Play. [Player playtrace](../../apps/game/src/playtrace.rs) · [Route focus](../../crates/engine-core/src/play_route_replay.rs) · [Headless replay](../../apps/headless/src/replay.rs) · [Native route fixture](../../apps/editor-e2e/world-route.test.mjs)

## Design

- Move the gameplay trace model and bounds to engine core so both hosts consume one validator and input vocabulary. Use a versioned playtest envelope with project-relative entry scene, project and playable asset fingerprint, effective fixed rate, gameplay input and tick records, and route observations. The fingerprint hashes canonical project data and the sorted playable dependency identities and content hashes. It stays stable when a matching project is copied or exported. Keep the existing headless replay schemas and Player QA capture readable through their existing entry points.
- Record opted-in, accepted gameplay controls only. The trace captures gameplay keyboard, pointer look, and controller inputs routed to the active Play owner. It records committed ticks and scene transitions, actor positions at a fixed sampling cadence, and named checkpoint crossings. Configure checkpoint names through bindings to existing sensors. Report elapsed ticks and checkpoint order plus idle time from successive position samples. Scope observations to the current run and scene generation.
- Reuse native file selection for trace input and output. Save to a new file through the bounded scene I/O writer. Use the current Player capture bounds of 1 MiB, 4,096 records, 100,000 ticks, and 16 held keys per sample. When a bound is reached, stop recording and label the accepted prefix. A replay accepts only the typed gameplay input, pause, tick, and observation variants. Inspect and validate the entire envelope before Play starts.
- Editor commands start recording before entering Play, stop and publish, replay in an isolated Play run, or compare two result summaries. Refuse deterministic replay of a mismatched fingerprint and report the mismatch. Allow summary comparison across authored revisions with both identities visible. The ordinary Player offers the same recording and replay via explicit local arguments. [Scene I/O](../../crates/runtime/src/scene_io.rs) · [Editor Play lifecycle](../../crates/engine-core/src/editor/play.rs) · [Core simulation outcomes](../../crates/engine-core/src/simulation_session.rs)

## Implementation

1. Extract the shared typed records from the existing native capture and replay parsers. Add validation for ordering, finite values, legal input codes, binding names and bounded counts. Preserve old headless fixtures and legacy Player output.
2. Subscribe the recorder to instance-owned gameplay input and committed tick and trigger outcomes. Resolve actor focus in ordinary and streamed scenes. During replay, deliver inputs before their ticks and wait for the ordinary transition preparation when a recorded boundary requires it. A failure or timeout ends the replay with the scene and tick in the result.
3. Wire Editor and Player to the shared playback driver. An active replay owns its inputs until completion or cancellation. Add read-only route summaries and comparison of checkpoints, duration, and idle intervals.

## Acceptance

- Test older replay formats, copy and export fingerprint equivalence, changed dependency rejection, size and time bounds, checkpoint ordering, paused input, stale run samples, and failed transition behavior. Verify malformed or mismatched traces leave authored state intact.
- Record a route through checkpoints and a scene transition in a fresh project. Reproduce the checkpoint order and fixed-tick results through Editor Play and an independently running Player. Compare a revised route with the original summary. Test focus loss and cancellation and append a visible route result to native QA evidence.
- Compare tick cost with recording disabled and enabled, report encoded size and observation count, and confirm counts stop at the bounds. Review the gameplay-only input filter, host-selected paths, file overwrite protection, and trace contents. Audio, text entry, display captures, and personal paths are outside the trace format. [Replay verification guide](../../docs/testing.md#headless-replay)
