# Mobile Player planning

2026-12-30 · main at f65e4a26 · local draft · planning only

The [roadmap](../roadmaps/mobile-player.md) defines Android device checks, desktop export regression
checks and an iOS feasibility decision. The Editor stays on desktop. The cybersecurity app is independent.

Reviewed Git status, Rust manifests, Player lifecycle, Vulkan selection, scene audio and compiler export.
Existing source and task changes belong to other work. Only this note and the roadmap were added.
No builds or device tests run. Device access and SDK availability remain unverified.

Next step for implementation once requested is to inventory an ARM64 Android test device and check the
Player dependency graph against the Android target. Record first-frame and resume results before estimating rollout.
