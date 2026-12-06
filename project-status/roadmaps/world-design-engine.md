# World design engine roadmap

The baseline is `4c87fa9ef8030f01c4520c92b900ef839b4b8e5b`. The [design index](../../designs/world-design-engine/README.md) links the implementation documents and [qualification procedure](../../designs/world-design-engine/qualification.md). This roadmap numbers its own milestones. Earlier terrain and world-map milestones retain their historical identifiers and verification records.

| Order | Work | Prerequisites |
|---|---|---|
| Gate A | Verify the stock baseline package and reusable authoring path | Committed baseline |
| 1 | Cameras, measurement, and modular authoring | Gate A |
| 2 | Terrain editing and collision | Gate A |
| 3 | Erosion, drainage, and water | 2 |
| 4 | Biome and foliage generation | 2, 3 |
| 5 | PBR materials and mips | Gate A |
| 6 | Lighting, shadows, and exposure | 5 |
| 7 | Atmosphere and volumetrics | 6 |
| 8 | Time of day and weather | 6, 7 |
| 9 | Spatial audio and acoustics | Gate A |
| 10 | Playtest recording and replay | 1 |
| 11 | Visibility and LOD | 5 |
| 12 | Active-region streaming and memory | 8, 10, 11 |
| Gate B | Qualify four finished native reference projects | 1–12 |

Close milestones in order. Work toward each fixture through the supported release profile and evaluate the results under the shared qualification procedure. The [task handoff](../tasks/world-design-engine.md) owns current status and evidence.

Gate A passed. All twelve milestones have native evidence through the packaged Editor and independent Player. All four Gate B reference projects passed their functional workflows. Final release qualification still calls for direct audio checks and broader visible performance and memory measurements. The handoff records the fixtures, packages, and measurement scope.
