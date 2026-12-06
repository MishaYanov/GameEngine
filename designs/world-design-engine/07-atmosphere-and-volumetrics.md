# 07. Atmosphere and volumetrics

**Status** · Packaged Editor and independent Player qualification passed for opaque depth, both quality levels, resize, zero density, and HUD parity. Directional occlusion and silhouettes also passed renderer readback checks. This milestone follows [lighting and exposure](06-lighting-and-exposure.md). See the [roadmap](README.md), [qualification workflow](qualification.md), and [results](../../project-status/tasks/world-design-engine.md).

## Existing path

The authored Scene Environment already supports analytic fog with a linear tint, density, base height, falloff, and start distance. Runtime turns it into a renderer uniform and configures the scene sky, ambient light, and fog. The current fragment shader approximates transmission analytically. Vulkan frame recording owns the depth attachment and the order in which scene passes draw. Keep this analytic mode selectable as the simple fog mode.

[Analytic fog settings](../../crates/engine-core/src/components/fog.rs) · [Runtime environment projection](../../crates/runtime/src/scene/render.rs) · [Existing lighting and fog uniform](../../crates/renderer/src/vulkan/lighting.rs) · [Vulkan frame recording](../../crates/renderer/src/vulkan/frame/recording.rs)

## Authored and runtime contracts

Add an optional volumetric fog profile to Scene Environment. It includes linear tint, density and height falloff from 0 to 1 per scene unit, finite base height, nonnegative start distance, a finite end distance greater than start, scattering intensity in the range 0 to 1, phase anisotropy in the range -0.8 to 0.8, and a Low or High quality setting. A volumetric profile uses the HDR scene path. Preserve legacy analytic settings in the scene so switching modes or a device fallback can use the author's existing values. Omission retains the baseline scene settings and frame path. Zero density produces transparent fog.

Integrate one height-dependent medium and the selected directional light with single scattering and directional shadow samples. Include sky and ambient as broad illumination and use the authored tint for the medium. Evaluate at half resolution within the active render region. Use 16 integration steps in Low and 32 in High. Clamp the ray end to scene depth and authored end distance. Derive eye rays from the inverse view-projection so perspective and orthographic views have the appropriate origins and directions. For background pixels use the valid end distance. Use a depth-aware resolve and the composition `in_scattered_radiance + transmission * scene_radiance` before exposure.

Composite the fog over sky and opaque geometry. Draw translucent and particle content afterward with per-fragment attenuation from the same density profile to its own depth, and draw screen-space UI after exposure. Reuse HDR and depth resources across frames. Resize or change quality by preparing a complete new set before replacing active resources. A device with an unsupported HDR or sampled depth format reports the fallback and uses the existing analytic path. A disabled profile produces zero volumetric dispatches.

## Implementation steps

1. Add bounded scene settings and an Editor mode selector in the existing environment controls. Validate the active HDR contract, numeric limits, and quality before preparing resources. Pass a single environment value through shared runtime synchronization to both native hosts.
2. Extend Vulkan pass ordering to expose opaque depth for sampling and add the half-resolution scattering and full-resolution resolve. Keep extinction, depth, and light terms finite and nonnegative. Route the directional shadow path from milestone 06 to the integration pass and apply the same color-space and exposure ordering in both hosts.
3. Add renderer resource counters and per-pass timing where supported. Release intermediate images through the existing frame retirement path on resize, fallback, and teardown. Verify the fallback path independently before enabling the new capability in the Editor.

## Verification

- Compare transmission for homogeneous density to the analytic Beer–Lambert result. Check zero density, finite limits, orthographic rays, unusual viewport aspect ratios, and invalid profile rejection in focused tests.
- Build a parallel-pillar fixture and a dark corridor lit by a directional source through a slit. Check depth stops at the wall, correct near silhouettes against bright fog, shadowed and illuminated scattering, and corresponding Editor and Player results in the exported scene.
- Repeat the fixture through resize, quality switches, disabled mode, and simulated format fallback. Check for stale resources and unexpected volumetric work in the analytic path. Record GPU time, intermediate bytes, and resolution for both quality levels in matched Release runs.
