# Crossroads and P4–P7

2026-12-14 on local main. The previous [playable projects](playable-projects.md) milestone is committed as
`aa4cde5`. The standard 0.1.198 Windows installer and checksum are in
`D:/Builds/Game Engine/20261214-playable`. Archive integrity, portable and extracted launcher checks,
ten bundled help sources and six desktop cases passed against this baseline. An isolated update feed
also passed 36 checks covering signatures, updates and recovery, plus version and tamper checks.
These checks did not install over a live application, sign production code or publish an update.

## Ten milestones

1. **Release baseline.** Freeze the reviewed changes and build and verify the installer before distribution.
2. **P4 gameplay.** The Expedition module registers in both standard and example profiles. State belongs
   to Play. Interact with bound characters and collect timber, oil and herbs. Health, supplies, trust
   and the quest stage feed the HUD, dialogue, reward and ending.
3. **P4 authoring.** Game Builder exposes Expedition settings and scene bindings. Crossroads ships as a
   New Project choice with editable actors, input actions, documents and a reusable World Builder recipe.
4. **P4 persistence.** Standalone Player checkpoints are scoped to the project and scene in the local
   user profile. Manual save and resume use F5 and F9. Play in the editor and recorded runs leave
   the local slot alone. F10 restarts. Edits that change the saved project or scene start a fresh slot.
5. **P5 landscape.** Curved streets, sidewalks, native rivers with carved banks, adjustable flow and
   blended biome edges use the preview and apply workflow. Rivers have a level surface 1 cm below
   world zero. Bridges stay straight.
6. **P5 settlements.** Area lots support spacing, density and Workshop mix. One or two floors are
   available. Two-storey buildings need at least 6 × 8 metres. A ramp under the visible stairs lets
   a controller reach the upper floor. Navigation tests cover both inns and the west cottage.
7. **P6 living world.** Daylight and rain affect visibility and exposure. Keeper and ranger schedules,
   shelter, wildlife grazing and flight are part of Expedition. Village standing unlocks the ranger's
   aid. Ranger standing lets players approach deer more closely. Custom environment tracks replace
   procedural lighting and disable generated storms and exposure damage.
8. **P7 planning.** Private game and story documents include tasks, prerequisites and links to current
   scene roles and gameplay evidence. Project plan identifies missing work and proposes focused steps.
   MCP reads shared revisions and can propose a completion for desktop approval.
9. **P7 testing.** A detached keyboard route follows the forward trail, talks to the keeper, gathers
   supplies, serializes and restores a checkpoint and lights the beacon. Check results expire after
   edits. Custom layouts with turns need a recorded Replay or manual verification.
10. **Playable release.** The Windows desktop test creates the project, verifies both checklists,
    starts and stops Play, exports, moves the source offline and smoke tests the independent Player.

## Play the starter

Choose **New Project → Crossroads**, enter a project name, create it and press **Play**. Use W/A/S/D
and mouse look. Press E near Mira, then follow the gold-banded posts north. Take the timber on the
left and oil on the right. Use E again at the signal lantern. I opens the pack and H uses herbs.
Visit the ranger in the west cottage for a gift or rest at the camp. The exported game resumes with F9.

## Verification

The integration run of `python -B test_all.py` passed all five suites with 2,148 Rust and Rustdoc
passes, 44 ignored, 1,212 editor tests, 17 dashboard tests and 167 Python tests. After separating
village and ranger standings and limiting rain to the particle budget, all six Expedition tests passed.
The packaged desktop route ran through project creation, both design documents, Play, editing day
length and undoing that change, export and offline Player startup with a checkpoint restore.
The standalone smoke test round-trips progress in memory and installs the restored GPU scene.
File replacement, read limits and slot separation have separate tests.

The 0.1.199 release directory is `D:/Builds/Game Engine/20261214-crossroads`. Keep the installer,
playable export, editable project and checksums together. The standard package contains the starter
generator. It requires no example-project feature or network service.

## Review after 0.1.199

On 2026-12-14 the review covered `aa4cde5..85c2367`. Fixes are local and uncommitted on
`main` at `85c2367`. The existing installer and release files are unchanged.

- Game Builder, the gameplay catalog and Player now agree on eligible actors, active controls,
  restored pickups, the completion badge and the startup scene used for a checkpoint.
- World Builder checks sidewalk corners and rejects folded bends. River edits respect eraser
  coverage, work limits and cancellation. Crossroads checks both supply orders and single-supply
  quests. The route still assumes a forward trail along negative Z.
- Project plan distinguishes the two village maps. The editor keeps concurrent drafts. Revoking
  document access cancels pending proposals. Task approval preserves the original file layout,
  and the MCP check report keeps local failure details private. Ten guides were updated.

`python -B test_all.py` passed with 2,158 Rust and Rustdoc tests, 44 ignored, 1,218 editor tests,
17 dashboard tests and 167 Python tests. The host rerun using the packaged worker passed 266 tests
with one ignored. All eight site checks and seven packaged desktop cases passed. Simulated Windows
keys in three isolated Player launches verified autosave, F5, F9, quest completion, F10 and a
mid-game change to the scene file. External MCP clients and installer upgrades were outside this run.
The next release needs a new build from the reviewed tree.
