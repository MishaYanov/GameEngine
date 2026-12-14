# Terrain authoring and particle preview

December 7, 2026 · Local work on `main` over `390ebe6`.

The Editor offered terrain creation in streamed cell scenes even though the engine requires Terrain Tiles in the
persistent world scene. `World Map` now offers **Edit Terrain** for a selected cell. It opens the persistent world and
passes the selected bounds to Terrain Tools. The Scene terrain panel also links back to the terrain owner when a cell
is open. **Fit to this cell** chooses a sample grid that exactly covers supported cell bounds at the host’s coordinate
precision. Fitted tiles are separate terrain groups. Use adjacent tile creation for linked sculpting across a seam.

Terrain Tools identifies the scene and region, keeps stroke confirmation visible when the form scrolls, and preserves
the Hierarchy and Inspector while the tool is open. Surface tint uses the existing material command and draw constants.
Canonical scene storage keeps the optional opaque RGB tint on the tile. Scenes using the new field require the updated
Editor and Player. Existing scenes without terrain tint load as before. Scene diagnostics
that replace material colors offer **Show Materials** to return to Lit.

Particle Designer keeps the native Scene visible outside the dialog rectangle. The clipping region follows moves and
resizes, and modal ownership blocks background input. The isolated Windows test exercises open, pause, restart, drag,
outside click, close, clipping and panel geometry. The earlier terrain seam test covers pairs in one connected terrain,
including native paint, sculpt, save, reopen and standalone Player rendering.

All 1,102 Angular tests and the 32 focused Rust tests passed. The three Windows cases passed with a disposable project
and the Vulkan screenshot layer. The two-cell case created ground from different World Map selections, colored each
tile, sculpted the second, saved, restarted the Editor and verified the asset revisions, both swatches and green
terrain pixels from the reopened scene. The seam case captured the two painted layers in Editor Scene, Editor Play and
the exported Player. The Particle Designer case captured Win32 clipping and compared Scene and dock rectangles
before, during and after preview.

The verified portable package is `D:/Builds/Game Engine/Milestones/Editor Authoring Preview`. Its 14 copied files
matched the tested package. Editor SHA-256 `626D1043C2C38C2FFFA29CFBE6B433CCA8C8993145BB134FF27B4F703EB79001`.
Player SHA-256 `4DDC0874848B7FFF5168877C297FDFBAD64021624D1A3AA703196F9AB2463614`.
The separately updated installed Editor was at `7399C78736E7931707120A69592208B5F21F36249A64D2D6A1A0EB32CEB4B669`
when the portable package was copied. The preview tests did not run against it or against the user’s project.
