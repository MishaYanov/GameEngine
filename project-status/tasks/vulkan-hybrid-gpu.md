# Hybrid GPU startup · 2026-12-21

Local renderer work on main at e69d9a3a. The renderer agent implemented discovery and selection. Integration verified the Windows standalone player. No engine commit or installed tool changes.

The goal is to recover from incomplete adapter lists and open a compatible dedicated GPU first. The Vulkan device, selection and instance modules now bound enumeration retries, use device groups on persistent truncation and continue after an individual adapter fails. No driver or layer overrides ship.

Renderer suite reported 108 passes and 12 opt-in skips, including coverage in crates/renderer/tests/unit/vulkan/device.rs. The old player failed with INCOMPLETE under a temporary Vulkan test layer. The rebuild recovered via device groups and selected NVIDIA on an Intel UHD 770 and RTX 4070 system. Ordinary startup and two scene cycles also passed.

Next verify on the reporting AMD and GTX 1650 laptop with default driver settings. Confirm the selected device in the startup log. The simulated failure does not identify which vendor layer caused the original error.
