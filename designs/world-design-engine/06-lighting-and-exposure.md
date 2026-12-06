# 06. Lighting, shadows, and exposure

**Status** · Packaged Editor and independent Player qualification passed. The adaptive measurements use a fixed court view. This milestone lets a game author use one shadow-casting local light, bake an indirect lighting contribution, and tune the exposure response. It follows [PBR materials](05-materials-and-textures.md). See the [evidence](../../project-status/tasks/world-design-engine.md) and [qualification workflow](qualification.md).

## Existing path

Core stores scene lights and authored Light components. Runtime projects entity transforms into the shared renderer light list. The renderer supports up to 16 lights and chooses a directional shadow caster from that list. The scene environment also carries ambient fill and sky exposure. The current sky exposure applies to sky lighting, so whole-frame exposure requires a separate image path. Editor Play and Player already share runtime scene and light conversion.

[Light component](../../crates/engine-core/src/components/light.rs) · [Scene environment](../../crates/engine-core/src/components/sky.rs) · [Runtime light conversion](../../crates/runtime/src/scene/render.rs) · [Lighting uniforms](../../crates/renderer/src/vulkan/lighting.rs) · [Frame recording](../../crates/renderer/src/vulkan/frame/recording.rs)

## Authored and runtime contracts

Add Spot to the typed Light component. Its cone uses finite angles with a nonnegative inner angle no wider than the positive outer angle, and an outer half-angle below 90 degrees. Follow the existing world forward direction. Add optional lighting settings to the scene environment. They hold one optional enabled Point or Spot entity key for local shadows, an optional diffuse probe-grid asset reference, and an exposure mode. Existing scene defaults select legacy output and the current directional shadow behavior. Local shadow selection is deterministic because it comes from an authored entity key. The existing total of 16 lights includes the selected caster.

Use a 512×512 shadow image for a Spot and six faces of the same extent for a Point. Retain the directional map. Finite light ranges and cone angles, referenced entity type, and image capacity are verified before publishing. Sample only the selected map for the matching local light. Use the existing masked caster rules. Retain the old frame resources when a candidate fails so a partially created shadow map never becomes active.

Use one bounded axis-aligned diffuse probe grid per scene. Its versioned asset stores bounds, dimensions, RGB irradiance samples, and a fingerprint of the static bake inputs. Permit 2 to 16 samples per axis and up to 4,096 samples total. The initial bake uses a fixed, deterministic set of 64 directions per sample. Estimate a single diffuse bounce from eligible static opaque surfaces under direct light and include sky or ambient for rays that leave the scene. Sample the result with trilinear interpolation. Blend to the authored ambient near the grid boundary. Mark changed bake inputs stale and require a refreshed bake before exporting a scene that depends on it.

Exposure modes are legacy, manual, and adaptive. Manual and adaptive modes opt into a linear floating-point HDR scene target, followed by exposure and luminance-preserving tone mapping before the existing screen-space UI. Author manual compensation and adaptive EV bounds in a finite range of -8 to +8, with separate brightening and darkening time constants from 0.05 to 10 seconds. Meter log luminance on a 16×9 downsample before UI. Use the target EV `log2(0.18 / metered_luminance) + compensation` with a positive luminance floor and authored EV clamp. Smooth toward the target on the GPU using presentation elapsed time and the selected time constant. Reset adaptation to the clamped authored compensation when starting a new render view or switching scenes. Use a capability diagnostic and the legacy path if the required HDR attachment format is unavailable.

## Implementation steps

1. Extend typed scene and light validation, undoable Editor controls, runtime light projection, and scene synchronization. Diagnose conflicting or unavailable selection on load and export. Make applying the current scene's edits conditional on the scene revision.
2. Allocate shadow faces as one owned renderer resource, with explicit image transitions and frame retirement. Render only for a valid selected local light and preserve the existing directional pass. Verify masked rendering across both maps.
3. Add probe-grid authoring and bake on a cancellable job. Bound grid and geometry traversal before allocating output. Include the source scene revision and content fingerprint with the candidate. Publish the validated asset through the project catalog and follow its reference during export.
4. Add the HDR target, GPU luminance reduction, adaptive state, and final exposure and tone-map pass. Compute smoothing from bounded presentation elapsed time. Share renderer inputs across Editor Play and Player. Keep Game UI out of metering and tonemapping.

## Verification

- Test old light and scene documents, invalid cone and light references, probe bounds and stale bakes, exposure math and clamping, and a failed shadow or HDR resource preparation.
- Place a Spot and Point behind a wall in separate saved test variants. Native captures should show each light illuminating the exposed region and be occluded behind the wall. Test the six cube faces and angular seams for Point lights, directional shadows, and masked casters.
- Compare a baked indirect-lit corner against an ambient-only control and a clear indoor–outdoor route against manual exposure. Verify the screen-space UI colors against their legacy reference. Compare matched times and manual EV first across the two hosts. Check the adaptive response stays within bounds and meets its authored time constants.
- Measure GPU time, shadow passes, HDR allocation, and resource retirement using identical visible Release runs. Record hardware, dimensions, shadow type, and exposure settings. Compare with legacy and feature-off captures.
