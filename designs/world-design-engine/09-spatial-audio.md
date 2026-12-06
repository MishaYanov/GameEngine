# 09 · Spatial audio and room acoustics

**Status** · Editor authoring, native bypass, independent Player output, and mixer checks passed. Output pacing was measured with and without screenshot capture. PCM loopback and listening remain unverified. [Roadmap](README.md) · [Qualification](qualification.md)

## Current engine

The simulation emits committed scene-entry and event onsets. The native hosts resolve the same authored Audio Source settings, clip catalog, camera-relative stereo panning, volume buses, and scene ownership. On Windows, the scene player currently opens a WinMM output per voice. The existing audition plays a dry clip excerpt. [Audio Source settings](../../crates/engine-core/src/components/audio_source.rs) · [Scene audio events](../../crates/engine-core/src/scene_audio.rs) · [Native scene audio](../../crates/runtime/src/scene_audio.rs) · [WinMM output](../../crates/runtime/src/scene_audio/winmm.rs) · [Editor audition](../../apps/editor-host/src-tauri/src/editor/audio_audition.rs)

## Design

- Add optional acoustic settings to the authored scene environment. An acoustic zone has a stable ID, an axis-aligned volume in scene units, an integer priority, and dry/wet gain, decay, and damping controls. The highest-priority zone containing the listener wins. Overlapping equal-priority zones use stable ID order. An empty zone list yields the existing dry behavior. Global music and dry 2D sources bypass zone effects.
- Add an optional occlusion toggle to spatial Audio Sources, defaulting to off. Runtime resolves one emitter-to-listener segment against solid scene collision. Reuse the collision query primitives with audio-specific filters that exclude the emitter, listener, and sensors. Apply gain and low-pass targets from the obstruction result. Refresh observations at most once per voice per 100 ms and retain the last valid target between queries.
- Keep the existing scene audio ownership, 16-voice bound, clip format, bus levels, loop behavior, and event dispatch. Use one bounded software stereo mixer for these voices, with four preallocated 256-frame output buffers at the existing 16 kHz rate. Ramp audible parameter changes over 50 ms. Apply room effects with bounded damped feedback delays and clamp the final stereo PCM samples. Reuse canonical clips and keep the DSP usable without a device. A single Windows output owner submits completed buffers and releases them before device teardown.
- Reuse the Editor Audio workspace for authored controls and dry clip audition. Add a Play comparison control that bypasses acoustics for the live listener. Serialize zone and source settings through the existing typed scene commands and validate them in the core and compiler. Existing audio clip dependency collection supplies the export assets. [Collision query](../../crates/engine-core/src/collision.rs) · [Scene environment](../../crates/engine-core/src/components/sky.rs) · [Compiler dependency validation](../../compiler/src/dependencies/verification.rs)

## Implementation

1. Add typed settings, validation, and legacy defaults. Wire the Audio Source toggle and zone controls through revision-checked Editor edits. Use the same run and scene identity as committed onsets to discard obsolete acoustic updates.
2. Build the mixer around the existing voice start, cancel, and finish events. Implement output block recycling on the WinMM side. Keep allocation, clip loading, and collision queries outside the output callback. On device failure, report the error and clear the affected playback state while simulation continues.
3. Compute listener, zone, and obstruction parameters in the shared runtime. Connect Editor Play and Player to the same mixer inputs. Save and reopen a fixture with an exterior source, a movable listener route, an obstruction, and a room zone.

## Acceptance

- Unit tests check dry compatibility, panning, loop wrap, bounded voice admission, finite output, ramps, impulse decay, sample clipping, zone overlap ordering, and the filtered collision query. A headless fixture covers zone selection and obstruction targets without device playback.
- Editor tests cover setting validation, Undo and Redo, save and reopen, and the Play comparison control. Native Windows tests verify dry, obstructed, and room playback in Editor Play and the independent Player. Check the expected gain and high-frequency change in captured output, and confirm old buffers and voices retire when leaving the scene.
- Measure mixer CPU time, buffer refill time, underruns, and resident buffer bytes over a repeatable 16-voice route. Review finite authored gains and bounds, contained clip reads, bounded decoded data and filter state, stale owner rejection, and output buffer ownership during shutdown. [Performance measurement](../../docs/performance-baseline.md)
