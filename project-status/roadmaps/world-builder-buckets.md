# World Builder — draw with asset buckets

Proposed next phase after [Game Builder](../tasks/game-builder.md), 2026-12-14.
The first playable example is a forest clearing with a path, a perimeter wall, one placed gate and a ridge
that continues across two terrain tiles. A designer can rearrange the path without losing a hand-placed tree.

## The authoring flow

1. Open **World → Builder** in a scene or persistent world. Choose the extent, metres per grid cell and seed.
   Start empty, choose **Forest clearing**, or bring in the current Game Builder sketch as an editable copy.
2. In **Buckets**, drag compatible assets, reusable Props or static Game Builder layouts into named collections.
   A collection can be reused by multiple maps. A **Terrain** preset groups separate ground, grass, tree, rock and
   mountain buckets. The designer can leave unused groups empty.
3. Choose **Point**, **Line**, **Area**, **Brush** or **Erase**. Draw first and pick a bucket in the Inspector,
   or select a bucket before drawing. Lines have selectable segments. Areas have separate border and fill slots.
   Use the existing top-down World canvas with snapping, zoom and an editable control point list.
4. Select a shape to change its bucket, choose a segment to override one stretch, or pick an individual placement
   and choose **Use this asset**. The inspector shows the inherited setting and lets the user restore it.
   Drag an item to move and pin it. **Keep as scene object** detaches it from regeneration and reserves its space.
5. **Preview** shows the footprint, generated objects, collision issues, blocked placements, warnings and cost.
   **Reroll selection** changes only the selected fill, segment or unpinned item. **Generate world** previews all
   enabled layers in order. Apply the reviewed changes, playtest, then save or export a reusable world blueprint.

## What the brushes generate

| Drawing | Bucket and controls | Result |
| --- | --- | --- |
| Ground area | Surface materials, blend width, slope and height | Painted terrain weights with a feathered edge |
| Grass area | Clump assets, coverage, patch size, surface and moisture | Patches with bare spaces, oriented to the ground |
| Forest area | Weighted species, minimum trunk distance, canopy radius, slope and scale | Spaced trees with understory clearances |
| Ridge line or mountain area | Height profile, width, falloff, roughness and optional crag assets | Continuous raised terrain with rock accents |
| Wall line or boundary | Straight, corner, gate and end pieces, nominal length, heading and incline limit | Joined modules facing along the line, with deliberate openings |
| Path | Width, shoulder, ground material and clearance | Projected trail with an exclusion strip for later vegetation |
| Point or cluster | One fixed model, weighted Props or a static layout | A landmark or repeatable group with a shared pivot |

For a wall around a clearing, set the border to **Stone walls**, change one segment to **Wood fence**, then pin
one **Gate** at the path crossing. A reroll changes compatible wall variants while the fence and gate stay in place.
Weight controls which compatible asset wins. Density controls how many positions are sampled. A fixed asset still
has to fit the surface, footprint and clearance constraints. Flag a conflict instead of silently substituting it.

## Generation and ownership

- Persist versioned bucket, drawing and world preset documents in project authoring storage. Keep stable IDs for the
  world, layer, drawing, segment, slot and entry. Record the selected revision of each bucket. Show an update diff
  when a shared bucket changes. Store resolved asset and mesh IDs with portable path hints for remapping.
- Use world XZ coordinates. Give each point and line segment a persistent ID. Retain editable line widths, polygon
  rings, holes and brush masks. Reject crossed polygons and zero-length sections with a highlighted location.
  The most specific assignment wins, from pinned placement through segment, shape and layer default.
- Compute candidate randomness independently from world seed, stable drawing and layer IDs, candidate location
  and local reroll counter. Use a world-space lattice for areas and distance along the segment for lines.
  Use separate streams for entry, orientation, size and jitter. Sort candidates deterministically before spacing.
  Evaluate a border margin beyond each cell and give each output one owner to prevent duplicates at cell seams.
- Generate **height → erosion and drainage → surface weights → paths and structures → trees and rocks → ground
  cover → collision and navigation checks**. Mountain buckets primarily shape elevation. Base heights and recorded
  sculpt deltas remain distinct. Sample shared tile edges exactly once. Changes invalidate downstream layers only.
  Preserve manually sculpted terrain by default and require a reviewed replacement for conflicting edits.
- Reserve existing protected content, spawns, path corridors and pinned footprints first. For generated overlaps,
  apply explicit layer priority then stable ID. Fit line modules to available length using compatible socket pairs.
  Show any unmatched gap. Avoid stretching a gate or placing vegetation on a doorway.
- Extend existing biome generation with drawing ownership and masks. A single rectangular assignment per rule
  and scene cannot distinguish two shapes painted with the same bucket. Reuse terrain stamping, erosion,
  drainage, weighted biome sampling, trail resampling and the scene batch history. Existing hand-painted foliage
  remains independent. Game Builder layout imports are restricted to static map contents and exclude gameplay roles.
- Recompute previews on a cancellable worker. Keep the last approved result visible during a new preview.
  Bind approval to project generation, document revisions, asset digests and seed. Show added, moved, removed and
  preserved counts per layer. Publish one undoable edit per accepted batch. Leave prior authored state intact on
  cancellation, stale data or failed validation. Run the Player against baked scene assets without generator files.

## Milestones and acceptance

| # | Deliverable | Exit check |
| --- | --- | --- |
| 1 | Bucket library, weighted entries, compatibility and seed controls | Save a mixed tree bucket, reopen it, remove a source asset and reconnect it without losing weights |
| 2 | Point, polyline, polygon and brush editing with assignments | Change one side of a wall and its gate, undo and redo, then reopen with segment IDs intact |
| 3 | Seeded previews, exclusion masks, reroll and pins | Two draws of the same bucket regenerate independently. A reroll leaves the other shape and pins unchanged |
| 4 | Tile heights, ridge profiles, ground layers and erosion | Adjacent tiles have identical shared samples, consistent collision and normalized material weights |
| 5 | Trails and modular lines | A curved path crossing a wall preserves a selected gate and clears vegetation along both shoulders |
| 6 | Biome layers, grass clumps, species spacing and drainage | No tree overlaps a reserved path or spawn. Grass respects surface, moisture and slope filters |
| 7 | Whole-world composition, ownership, collision and navigation | Generate across a streaming boundary. Preserve manual edits, reject stale navigation and verify a walkable route |
| 8 | Portable world blueprints and dependencies | Round-trip a recipe into another project, resolve missing references and reproduce identical placements for matching inputs |
| 9 | Game Builder, design requirements and MCP | Review a cited proposal to change a bucket, preview a reroll and reject stale or revoked access without publishing |
| 10 | Native qualification and budgets | Complete the forest clearing from an empty project, edit one layer, undo, save, reopen and launch the independent export |

Start with one forest polygon and one wall line on an existing floor. Verify the placement rules and review flow
before adding terrain synthesis. Preserve the current four material layers per terrain tile and the existing biome
limits of eight palette items, 16 selected regions, 500 generated placements per region and 2,000 per edit.
Offer explicitly reviewed batches above those limits. Use instanced clumps for dense cover and show any skipped
placements before apply. Never silently truncate a world.

Extend the current MCP connection with bucket and drawing list/read operations, preview and review submission
for creation, assignment and regeneration. Transfer saved IDs and bounded overrides. Keep Apply in the Editor.
Support design references to a world layer, drawing and bucket. Treat source text as evidence and validate references
against the current project drafts.
