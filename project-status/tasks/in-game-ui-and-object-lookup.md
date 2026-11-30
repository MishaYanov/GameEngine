# In-game UI and object lookup

Implemented locally on 2026-11-29, native workspace on main at base 0c872ca.

- [In-game UI editor](../../designs/editor-viewport/in-game-ui-editor.md). The UI tab authors versioned HUD and Pause
  documents with anchoring, grouping, PNG widgets, bars, buttons, binding previews, and Rust attachments. Editor Game
  and Player share the runtime UI renderer and input model. Locomotion is a committed engine output. Cinder Oath
  supplies its game-owned health via the progress adapter. Castle Offense now has an authored HUD and Pause Menu in its
  D: project.
- [Object IDs and script lookup](../../designs/editor-viewport/script-object-identity.md). Inspector Object details
  shows the immutable key and manages scene-scoped script IDs. Script references accept scene roles and optional
  targets. Resolution uses the existing world index and validates handle generations. Reusable Props remap keys and keep
  external slots explicit.
- Security review hardened input scope, prototype-safe field dictionaries, bounded asset paths and dependency traversal.
  A bad UI attachment leaves the 3D scene available. Runtime script execution remains in the Wasm sandbox. Source
  compilation is a trusted authoring action.

## Verification

- 119 focused Angular tests, 2 core UI layout tests, 4 shared runtime UI tests and 4 compiler/Wasm integration tests
  passed. The final object, scene and Prop run passed 20 Rust tests. The identity review also ran a fuller scene-binding
  suite with 23 passes.
- Rust checks and scoped Clippy passed. Clippy reported existing warnings outside the UI work. The documentation site
  checked 29 pages and passed its 8 tests. Its Rust example compiled to Wasm.
- The final Windows Editor created, saved, assigned and exported a HUD in native Play. The current Castle scene
  presented in both Scene and Game, and the export staged 92 assets. The exported Player smoke completed and the
  crosshair was verified at the center of its 1600×900 frame.
- Windows did not grant foreground ownership to the separate native keyboard test instance. Physical Pause navigation
  and controller interaction remain unverified. The runtime input tests cover modal focus, neutral edges and button
  routing.
- Cinder Oath retains its legacy duel-only crosshair until an authored visibility binding can preserve all four phases.
  Current text rendering uses the existing bitmap font with ASCII fallback. Castle Offense does not yet have a gameplay
  health producer.

## Artifacts

- Editor at D:/Builds/editor/Game UI Editor - Final/Editor.
- Standalone game at D:/Builds/games/Castle Offense - Game UI/Castle Offense.
- Logs, screenshot, and previous Castle manifest/catalog at D:/Builds/qa/Game UI Editor.

## Editor layout and desktop follow-up · 2026-11-29

The Game UI Inspector shows offsets during a drag. The selected widget and its visible children move together.
Releasing commits one undo entry and Escape cancels. Center, Top, Bottom, Left, and Right anchor to the parent
or Canvas. Presets set zero offset and preserve the preview size of a stretched widget when its bounds are available.

Selection no longer overrides stacking. Parents paint behind their children, and Bring Forward and Send Backward
move siblings in document order. Widget opacity applies to the widget itself. Native Button text and focus outlines
also honor the button's opacity. Right-click Delete works on widgets and Scene Hierarchy objects. Native scene deletions
respect linked Prop ownership and share the existing undo transaction.

Ordinary dropdowns clip only the pixels they cover over the native Scene viewport. Modal dialogs still suppress it.
Assets offers Open in RustRover for registered Rust scripts, using the installed Windows launcher and the validated
script file. Launcher discovery and arguments passed the Windows regression. The IDE itself did not run in QA.

The demo-compatible portable build is
in [D:/Builds/editor/Editor UI Fixes/Editor](<D:/Builds/editor/Editor UI Fixes/Editor>).
Four packaged Windows regressions passed for dropdown clipping, scene deletion and Undo, HUD layout and layering,
and native HUD Play/export. The full Angular run passed 895 of 897. The same two pre-existing Behavior workspace
reference-picker tests still fail. Focused Rust and Angular regressions passed. Build and test data were kept on D:.
