# World design engine features

This roadmap delivers reusable tools and runtime systems through the Windows Editor, authored project files, compiler, and standalone Player. Each milestone starts from the existing engine feature and ends with a reproducible result in an ordinary project.

The starting point is `4c87fa9ef8030f01c4520c92b900ef839b4b8e5b`. Refer to the [implementation roadmap](../../project-status/roadmaps/world-design-engine.md) for dependencies and the [handoff](../../project-status/tasks/world-design-engine.md) for live status. The [qualification procedure](qualification.md) defines evidence for each milestone and for the complete engine release.

| # | Engine design | Main owner |
|---|---|---|
| 1 | [Cameras and level authoring](01-cameras-and-authoring.md) | Authored camera contract and native viewport |
| 2 | [Terrain and collision](02-terrain-and-collision.md) | Terrain assets, editor, and collision queries |
| 3 | [Erosion, drainage, and water](03-erosion-and-water.md) | Terrain processing, water assets, and renderer |
| 4 | [Biomes and vegetation](04-biomes-and-vegetation.md) | World Map and placement generation |
| 5 | [Materials and textures](05-materials-and-textures.md) | Asset loader, texture lifetime, and Vulkan materials |
| 6 | [Lighting and exposure](06-lighting-and-exposure.md) | Scene lighting, baked probes, and Vulkan frame passes |
| 7 | [Atmosphere and volumetrics](07-atmosphere-and-volumetrics.md) | Scene environment and Vulkan atmosphere |
| 8 | [Time of day and weather](08-time-of-day-and-weather.md) | Fixed-step environment state and presentation synchronization |
| 9 | [Spatial audio](09-spatial-audio.md) | Scene audio and Windows audio output |
| 10 | [Playtest recording and replay](10-playtest-recording-and-replay.md) | Input recording, replay contracts, and host integration |
| 11 | [Visibility and LOD](11-visibility-and-lod.md) | Runtime visibility and renderer submission |
| 12 | [World streaming and memory](12-world-streaming-and-memory.md) | Prepared region changes and resource admission |

## Shared design rules

- The authored format and validation live with their engine domain. An Editor action applies through the typed, revision-checked command path. Angular owns form and interaction state, and the native host owns the viewport and project session.
- Save and reopen exercise persisted values. The Play session owns transient simulation, while editor previews belong to the current project and viewport. Undoable actions publish asset dependencies with their scene changes and keep the previously usable state if validation or publication fails.
- Runtime and compiler resolve the same catalog identities. The export carries generated and imported dependencies through preflight and a verified staged copy. Native rendering and audio use fixtures that exercise the relevant behavior in both hosts.
- Additive settings default to the existing engine behavior when absent. Strictly validate new data before starting asset preparation, allocating large buffers, or activating runtime state. Test older scenes and projects through the normal load path.
- Keep optional settings and generated outputs bounded. Measure the affected workload before optimizing it and correlate measurements with the fixture and feature flags.

These rules build on the [typed editor contract](../../docs/adr/0001-editor-command-pipeline.md), [authoring and Play lifetimes](../../docs/adr/0004-authoring-play-and-editor-state.md), [asset identity](../../docs/adr/0006-asset-identity-and-import-pipeline.md), and [native viewport design](../../designs/editor-viewport/runtime-and-rendering.md).
