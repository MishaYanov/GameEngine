# Game Engine Editor hotfix path

November 30, 2026 · Windows desktop Editor · Base revision `5c8b8c1`

Restore the create → select → transform workflow first. Then make the Inspector and surrounding controls easier to read. Finish each milestone against a disposable project before moving to the next.

## Starting point

| Area | Evidence |
| --- | --- |
| Scene creation and clipping | The running Editor showed a newly created Cube selected in `castle_map_rev0`, with cube faces filling the Scene pane. The project had unsaved changes. Use a separate reproduction project for edits. |
| Rotate and Scale | The native checkout has a candidate fix that frames a newly selected mesh if it crosses the Scene camera's near plane. The regression test performs Rotate and Scale gestures after reframing. A separate frontend candidate keeps Scene focus after creating from the native context menu. |
| Surface Snap | The native checkout has a candidate fix that preserves the center handle's initial grab offset and uses the grid increment along the hit plane. |
| Verification so far | All **80 native viewport tests** passed. The staged focus fix passed **96 focused Angular tests**. The staged tooltip template and TypeScript parsed successfully. No updated portable build has been exercised in the visible desktop workflow. |
| Work in progress | The focus and tooltip candidates are in `.editor-fix-stage` in the Codex working folder. Inspector work stopped after inspection. The light-guide prototype is in `.light-guides-stage`. |

## Milestone 0 · Reproduce on a clean fixture

- Create a disposable blank scene with a cube, a floor, and an accessible wall. Record the build path, viewport size and DPI, camera projection, active tool, and snap settings. Use the current portable build for the baseline and a candidate build when checking the fixes.
- Reproduce through the Scene context menu, Create toolbar, and Hierarchy. Record the selected object, where focus lands, and what is drawn before and after creation. Capture the close-up clipping case in perspective.
- Reuse the [Windows desktop test harness](apps/editor-e2e/README.md) and add a test only where it protects a behavior the existing tests miss.

**Pass** when each failure has a repeatable setup or is explicitly marked as intermittent with its best observed conditions.

## Milestone 1 · Create, select, Rotate, and Scale

- Integrate the Scene-menu focus fix and verify click plus keyboard controls on the Windows child viewport. Keep the new object selected and visible in the Hierarchy.
- Qualify the near-plane candidate. A cube created close to the camera remains reachable, and a cube placed in an already usable view leaves the view steady. Check perspective, orthographic, and a resize after creation.
- Test the Rotate ring, Scale axis and uniform handle on the new cube. Match the visible handle to its hit area. Check a normal commit, Escape cancellation, focus loss, and Undo. Keep authored camera data separate from Scene navigation.

**Pass** when the newly created cube can be rotated and scaled immediately by mouse and by the E/R shortcuts, with one Undo entry per committed drag.

## Milestone 2 · Surface Snap

- Drag the center Move handle from its center and edge. Verify that Surface Snap retains the grab offset and that the selected cube contacts the actual target surface.
- Check floor, wall, and sloped mesh targets with Grid Snap off and on. Include a deliberately off-grid contact so the test distinguishes grid quantization from a lucky placement. Verify behavior when the cursor leaves the surface and when the drag is cancelled.

**Pass** when placement stays predictable, contact is maintained, and Undo restores the original transform.

## Milestone 3 · Tooltips

- Integrate and test the staged Scene-toolbar tooltip. Check ordinary hover, rapid movement across buttons, keyboard focus, disabled-control explanations, and Escape.
- Check the tooltip beside the native viewport on Windows. Keep it readable and let the viewport receive input while a hint is visible.

**Pass** when the toolbar hints consistently appear on hover and focus for the same controls and dismiss cleanly.

## Milestone 4 · Object Inspector

- Lead with the selected object name and type. Group identity controls together. Give Transform a stable position, with clear Position, Rotation, and Scale labels, visible axis labels, and a reset action whose scope is obvious.
- Make component headers, enabled state, and primary actions easy to scan. Keep existing save, edit, collapse, and keyboard behavior. Verify light, camera, and mesh objects, as well as empty and multi-selection states.
- Use the current Inspector layout and theme tokens. Review at approximately 180 px and 320 px panel widths and at common Windows display scales.

**Pass** when a user can identify the object, edit its transform, and find its components without horizontal clipping or hunting through the panel.

## Milestone 5 · Editor visual polish

- Use Blender side by side as a benchmark for density, alignment, and visual hierarchy. Keep Game Engine's own layout and visual identity.
- Review Inspector, Hierarchy, toolbar, and Assets together. Align control heights, icon weights, and spacing. Give selection, hover, focus, and disabled states a consistent treatment. Use accent color to communicate state and action.
- Capture matched desktop screenshots before and after at normal and narrow window sizes. Review focus visibility and legibility alongside visual consistency.

**Pass** when the workspace reads as one coherent editor and tool state is easy to distinguish at a glance.

## Milestone 6 · Package and qualify

- Run the relevant Angular specs from `apps/editor` and `cargo test --locked --offline -p app --lib viewport_` from the repository root.
- Build an updated portable Windows Editor and repeat the milestone workflows using the disposable project. Check that editing guides stay in Scene and that Play still works. Record the package path, results, and any remaining repro steps.

**Pass** when the new package passes the native viewport, Surface Snap, tooltip, and Inspector checks in the real desktop app.

## Follow-up work

- **Light guides.** Review the staged Point range sphere and Directional aim arrow after the hotfix. The current engine supports Point and Directional lights. A Spotlight cone belongs with support for a Spotlight light type.
- **Foliage.** Identify the intended Blender file or game scene before changing its assets. Review grass at ground level and in wide views. Vary clump spacing, height, and density and keep paths and other intentional clearings readable.
