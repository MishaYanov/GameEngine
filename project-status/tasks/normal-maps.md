# Normal-map support

## Trilinear normal textures · 2026-12-27

Local change on `main` at `f65e4a26`. The ordinary static and skinned glTF paths now honor explicit
`LINEAR_MIPMAP_LINEAR` normal bindings. Linear and omitted filters retain base-level sampling. Unsupported
filters and wrapping still fail validation. The existing opt-in PBR policy is unchanged.

The bridge, `engine-core/src/animation/asset.rs` and runtime glTF loader preserve the sampler per binding.
The runtime asset manager shares the PBR tangent-normal reduction and upload code, separates cached samplers,
and budgets each complete chain before GPU allocation.

The feature launcher ran 40 focused offline Cargo tests across bridge, engine-core, runtime and renderer.
Two headless Vulkan checks passed on an RTX 4070, including a pixel comparison of minified base-only and
mipmapped normals on static and skinned geometry in `renderer/src/vulkan/frame/recording/surfaces.rs`.
Installed builds were unchanged. Packaged verification remains open for the next Player build.

## Original delivery

**Status** · Implemented and verified on Windows for the Castle Offense pilot, November 28,
2026. Milestones 246–256. [Verification](../verification/normal-maps.md)

**Delivered** · Static, instanced, reflected, and skinned tangent-space normal maps. Embedded and contained external
glTF images. Independent normal UV coordinates and bounded MikkTSpace generation. Blender export and stable texture-only
reimport. Prop Workspace inspection and a per-preview comparison control. Castle Offense brick and flagstone use the
verified Fantasy Castle textures.

**Builds
** · [Portable Windows Editor](<D:/Builds/editor/Normal Maps/Editor/game-engine-editor.exe>) · [Castle Offense project](<D:/Projects/Castle Offense/project.json>) · [Standalone Castle Offense](<D:/Builds/games/Normal Maps/Castle Offense/game.exe>)

**Verified** · Packaged Editor Play, Save/Reopen, native export and copied Player startup, 30 Castle collision and route
checks, Blender 4.0 and 5.3 static and character exports, and sampled A/B frame and resource cost on an RTX 4070. The
report records the base-level sampler scope and benchmark coverage.
