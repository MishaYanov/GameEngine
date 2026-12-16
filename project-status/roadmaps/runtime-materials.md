# Runtime materials and visual effects

Engine features only. No project-specific gameplay or content belongs in the engine.
See the [active handoff](../tasks/runtime-materials.md) for progress and verification.

| Milestone | Checkpoints, in implementation order | Gate |
|---|---|---|
| M01 Runtime parameters | Typed saturation and formats, transactional interpolation, machine input and actions, instance stream, native synchronization, Inspector, independent export | Two shared meshes, one animated override |
| M02 Material assets | Catalog and definitions, inheritance, typed values, authoring, script and Timeline adapters, reimport and export | A · Shared defaults and independent overrides across scenes |
| M03 Environmental time | Fixed-step scaling, weather and water, optional animation domains, authored actions, replay and transitions | Environmental pause leaves gameplay responsive |
| M04 Post-processing | HDR targets, grading, bloom and vignette, profiles, preview, resource retirement | Compose world effects before overlays |
| M05 Localized effects | Object weights, spatial volumes, blending, streaming, visualization, native composition | B · Global, object and spatial effects during independent time control |
| M06 Advanced surfaces | Texture and normals, emission, dissolve, shadow masking, transparency, bloom | Matching coverage and bounded ordering |
| M07 Deformation | Bounds contract, visual displacement, normals and shadows, physical geometry, collision and navigation, rollback | Walkable surface matches geometry |
| M08 Lights and reflections | Light actions, environment mapping, probes, planar reflection, shadows, export | C · Integrated surfaces, physical geometry and illumination |
| M09 Programmable effects | Restricted schema, typed expressions, compilation, reflection, bounded caches, preview recovery, packaging and defensive review | D · Two new effects on unchanged binaries |
| M10 Visual graph | Typed ports, inputs, math, outputs, shared compilation, preview, subgraphs, migration and export | E · Full standard-package qualification |

For each checkpoint run focused regression checks, review and update affected Engine Developer guides,
verify the static site, and check the applicable performance counters. Verify a decisive case independently.
For each milestone inspect staged changes and create one local commit after acceptance. Record limitations
explicitly. Native results need the standard packaged Editor and a separately launched export with disposable
source unavailable. Browser mocks and headless replay cover separate, narrower claims.
