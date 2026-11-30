# Castle Offense grounding

Verified and applied on 2026-11-29 using local main at base 0c872ca. The map lives at
[D:/Projects/Castle Offense/project.json](<D:/Projects/Castle Offense/project.json>).
A new standalone export is
in [D:/Builds/games/Castle Offense - Grounding](<D:/Builds/games/Castle Offense - Grounding>).

All 3,380 original colliders and player controller settings match the pre-rain scene. The rain follow script moves only
its collision-disabled emitter. Deterministic forward and backward walk/jump replays produced identical player and
camera state with the emitter and script enabled or disabled.

The rendered terrain was 4.4 to 8.1 m above the support boxes at three spots on the flat shelf south of the curtain
wall.
Eight thin floor colliders now extend the existing support under that shelf. Their tops are within 3.5 cm of the visible
terrain in the sampled rectangles. They end at the visible ledge, preserving the approach and ravine. The project edit
adds just those colliders beneath Northeast Ground. The original scene and replay evidence are in
[D:/Builds/qa/Castle Grounding](<D:/Builds/qa/Castle Grounding>).

The released headless runner reproduced the fall on foot at the west ledge and settled below the terrain at all three
locations on the original map. The corrected map supported the player at all three. The bridge center and gate replays
produced the same final positions. The packaged Editor played and exported the corrected map, and the standalone game
passed first-frame and visor smoke checks. Live and exported game camera/collision results matched at the gate. A
walk over the actual cliff edge still fell. The screenshot does not identify the exact position of the reported clip.

A scalable terrain solution would bake a heightfield from the same data as the rendered terrain, keep authored boxes for
stairs, floors and walls, and show the collision surface in the editor. A separately verified jump over either south
bridge
rail still lands 9.7 to 9.8 m below the visible bank. Use those replays as terrain-heightfield acceptance cases. They
also need a probe for falling off the real cliff at z=-47.6 and for clearance beneath the bridge.

The next design is [Terrain collision milestones 257-268](../../history/roadmaps/terrain-collision-257-268.md).
Start with the deterministic synthetic and Castle replay fixtures. The live map and executable still use the verified
box-based repair described above.
