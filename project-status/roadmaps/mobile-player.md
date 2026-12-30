# Mobile Player roadmap

Keep authoring on desktop. Prove an exported scene works on Android before committing to wider device support or iOS.
The standalone cybersecurity app has no dependency on this work. Use an engine-owned sample for every milestone.

## 1. Prove the rendering path

Start with one physical ARM64 Android device. Record its OS, GPU, driver and Vulkan features.
Check the Player dependency graph for desktop-only build steps. Keep asset compilation on the host.
Build a minimal Android entry point using winit and load a staged scene from packaged assets.
Keep the initial Vulkan 1.3 and dynamic rendering requirements from
crates/renderer/src/vulkan/device/selection.rs. Log missing capabilities before initialization.

Pass when a debug APK renders a textured mesh from the project offline and survives ten background and
resume cycles. Release the surface on suspension and recreate it on resume. Check for duplicate runtime
sessions and lost scene state. If the device fails, isolate loader, feature and shader failures before
deciding whether to relax the GPU minimum.

## 2. Make a scene playable

Separate packaged assets from writable saves and logs. Map touch contacts to gameplay actions and handle
cancellation, screen insets and resize. Add mobile audio playback and interruption handling to the current
Windows-only scene audio path. Exercise a precompiled project script.

Pass when two fingers can move and interact simultaneously, an interruption clears held input and pauses
audio, and a cold launch restores the last checkpoint. Replay the same actions in the Windows Player.

## 3. Qualify performance and export

Measure frame times, peak memory and sustained performance on two different GPU families. Start with a
proposed 30 FPS target over 15 minutes on the sample. Tune resolution, shadows and effects based on traces.
Record supported device limits and test an unsupported configuration.

Reuse compiler/src/export.rs asset staging. Produce a debug APK and a release AAB from the desktop toolchain
before exposing the workflow in the Editor. Keep signing credentials outside project files and logs.
Verify clean install, update with save retention, missing SDK diagnostics and an unchanged Windows export.

## 4. Decide on iOS

With a Mac, Xcode and a physical iPhone, test the same sample through MoltenVK. Inventory unsupported
features and shader differences. Compare results with the Android measurements before estimating further
renderer work. Require touch, audio, restore, lifecycle and signed device installation checks for parity.

## Planning limits

Re-estimate after the first device run. No mobile build, performance budget or distribution workflow has
been verified. Track evidence in the [handoff](../tasks/mobile-player.md).
