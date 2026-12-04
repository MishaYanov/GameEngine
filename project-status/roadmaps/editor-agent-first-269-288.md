# An Editor built for creating games with AI · Milestones 269–288

**Status** · First implementation available in the Windows Editor.

The workspace now has Create, Play, and Ask Agent in one toolbar, with project-specific layouts. Assets
shows scene usage and missing references. The Inspector shows the selected object's hierarchy path and can
send its selection to the Agent. The Agent keeps a project brief, resolves targets, and can preview and apply
a rename, move, or point light with one Undo step. First Playable creates an editable key-and-door project
with an in-game prompt and a standalone export route.

The remaining roadmap work includes broader edit proposals, visual alternatives, automated Play replay,
and performance baselines across multiple fixtures and display scales. The Windows creation-journey test
measures one fixture. The longer-term acceptance checks below still apply.

The product test is whether someone can go from **“make a small key-and-door game”** to walking through it, changing one
rule, and launching an exported copy. They should be able to do the same work by hand, ask the Agent to explain a step,
or have it prepare a change for review.

The Editor already has an Inspector/Agent switch, pinned object and component references, local answers with sources,
a command palette, a large-tree Hierarchy, and guarded navigation from answers. The built-in worker currently receives
one question, one optional selection, and retrieved excerpts. Each answer is independent. The biggest improvement is
to give each task an editable goal, exact references, visible constraints, and a test for success. The Agent can then
make a concrete proposal and show what it verified.

~~~text
Castle Offense / Outer Ward       + Create       ▶ Play       ✦ Ask Agent
┌ Hierarchy ─────────┬ Scene / Game ────────────────────┬ Inspector / Agent ─┐
│ World              │                                  │ Target: West Gate  │
│   Outer Ward       │       Selected gate              │ Goal: Key opens it │
│     West Gate      │                                  │ [Show] [Review]   │
└────────────────────┴ Assets · Problems ───────────────┴────────────────────┘

Describe or point → confirm the target and goal → preview → apply → play → improve
~~~

**Delivery** · Milestones 269–273 make the Editor clearer and get the Agent onto real targets. Milestones 274–279
make common manual and assisted actions faster. Milestones 280–286 turn an intent into a reviewable, tested change.
Milestones 287–288 prove that a creator can finish a small game. Build and test in a packaged Windows Editor throughout.
Paths marked **new** are proposed. Snippets sketch the intended contracts.

## 269. Measure how long real creation takes

**Files** · [Desktop authoring tests](../../apps/editor-e2e/authoring.test.mjs),
[soak tests](../../apps/editor-e2e/authoring-soak.test.mjs), **new** `apps/editor-e2e/creation-journey.test.mjs`.

1. Record five existing tasks on a small blank project and a Castle-scale fixture. Create a cube, find and place an
   asset, change a transform, start Play, and ask about a selected object. Add a duplicate-name case and use the
   project's ordinary UI actions to drive the tests.
2. Measure input to visible feedback separately from command completion, model response, scene loading, and export.
   Record p50/p95, errors, clicks or keystrokes, and process memory. Keep reference evidence on D:.

~~~ts
measure('select object', {input: keyDown, visible: highlight, settled: inspectorResolved});
~~~

**Done when** · Each baseline is repeatable in the packaged Editor and records machine, viewport size, scaling, fixture,
and cold or warm asset state. Set working targets after measurement. Aim for p95 feedback within 100 ms for local
selection or menus on the reference machine, with visible progress for longer work.

**Resources** · [Existing Windows test setup](../../apps/editor-e2e/README.md) · [Interaction latency measurement](https://web.dev/articles/inp)

## 270. Make the workspace readable in one glance

**Files** · [Workspace markup](../../apps/editor/src/app/modules/editor/workspace/editor-workspace.html),
[workspace styles](../../apps/editor/src/app/modules/editor/workspace/editor-workspace.scss),
[layout preferences](../../apps/editor/src/app/modules/editor/workspace/workspace-layout-preferences.ts).

1. Put **Create**, **Play/Stop**, and **Ask Agent** in a stable row. Show project and scene identity in one breadcrumb.
   Keep the Hierarchy on the left, the canvas central, and Inspector/Agent on the right. Label Assets and Problems in
   the bottom dock.
2. Add optional **Build**, **Playtest**, and **Focus** layouts using existing panes. At narrower widths collapse side
   docks to tabs or drawers. Keep the canvas usable and retain work when switching panels. Restore the selected layout
   and sizes per project.

~~~ts
type WorkspaceLayout = 'build' | 'playtest' | 'focus';
~~~

**Done when** · A creator can locate Create, Play, and Agent immediately at 760, 1080, and 1440 CSS pixels. The menus,
scene identity, focus ring, and hit targets stay usable at 100% and 150% Windows scaling. Dragging a dock does not
cause input or render misalignment in the native viewport.

**Resources** · [Unreal Editor panels](https://dev.epicgames.com/documentation/en-us/unreal-engine/unreal-editor-interface) · [Godot Editor layout](https://docs.godotengine.org/en/stable/getting_started/introduction/first_look_at_the_editor.html)

## 271. Give menus, lists, and fields one clear visual language

**Files** · [Themes](../../apps/editor/src/app/styles/themes/), [context menu](../../apps/editor/src/app/shared/components/context-menu/),
[search picker](../../apps/editor/src/app/shared/components/search-picker/),
[design guide](../../apps/editor/projects/design-guide/src/), [viewport popup regression](../../apps/editor-e2e/viewport-popovers.test.mjs).

1. Define the typography, spacing, and contrast for compact rows, section headings, selected items, and warnings. Use
   labeled primary actions and tooltips with shortcuts for icon controls. Keep hover, focus, selection, and disabled
   states distinguishable in both themes.
2. Reuse accessible menu and search controls across panes. Reserve room for a second description line when needed.
   Explain an unavailable action beside the action and make long names readable. Preserve native viewport clipping and
   dismissal when a dropdown overlaps the scene.

~~~text
Make Child Of…
  West Gate       Outer Ward / Gates
  West Gate       Practice Room / Props
~~~

**Done when** · Long rows stay legible at 150% scaling. Keyboard open, search, selection, and Escape work, focus returns
to the trigger, and the 3D view stays visible around a menu. Cover populated, empty, busy, and disabled states.

**Resources** · [WAI menu button pattern](https://www.w3.org/WAI/ARIA/apg/patterns/menu-button/) · [WAI combobox pattern](https://www.w3.org/WAI/ARIA/apg/patterns/combobox/)

## 272. Show the same object in the canvas, Hierarchy, Inspector, and Agent

**Files** · [Hierarchy](../../apps/editor/src/app/modules/editor/workspace/scene-entities-panel/),
[Inspector subject](../../apps/editor/src/app/modules/editor/workspace/inspector-panel/inspector-subject.ts),
[Agent selection context](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-selection-context.ts).

1. Resolve stable typed targets once using the existing Inspector address and scoped native lookup. Show a name,
   hierarchy path, scene, and source/instance label in the relevant panes. Preserve permanent object IDs behind those
   readable labels.
2. Make local selection and task pinning explicit. A pinned Agent target stays visible and offers **Frame**, **Use
   Current Selection**, and **Unpin**. A deleted or stale reference offers reassignment. Opening a saved asset navigates
   to that asset and its authoring workspace.

~~~ts
type DisplayTarget = {address: InspectorSubject['address']; label: string; breadcrumb: string};
~~~

**Done when** · Two objects named West Gate stay distinguishable. Moving, renaming, or selecting an unrelated object
never retargets a pinned task. A linked Prop edit states whether it affects the source or one instance.

**Resources** · [Object identity design](../../designs/editor-viewport/script-object-identity.md) · [Existing context workshop](../../apps/headless/tests/fixtures/agent-context-workshop/)

## 273. Put Ask Agent where the work happens

**Files** · [Agent conversation](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-conversation.html),
[drawer mode](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/authoring-drawer.ts),
[workspace actions](../../apps/editor/src/app/core/editor/editor-actions.ts).

1. Add **Ask Agent** to the primary toolbar and selection context menus. Open the same composer with its subject
   prefilled when invoked from the Hierarchy, Inspector, or Assets. Preserve typed text when toggling back to
   Inspector or hiding the drawer within the project.
2. Offer three verbs in the composer. Use **Explain**, **Plan**, and **Diagnose**. Show what is attached beside
   the composer. Integrate proposal work only as its capability becomes available. Keep Stop and connection status
   accessible while an answer streams.

~~~text
Ask Agent     [West Gate · Open] [Collider · Remove]
Explain: Why does this stop the player?
~~~

**Done when** · Right-clicking a specific object or asset produces an inspectable target, and an answer can open the
actual property editor through the existing guarded navigation path. Typing survives a drawer toggle and clears from
view when switching projects.

**Resources** · [Agent answer navigation](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-answer-actions.ts) · [Human–AI interaction guidelines](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)

## 274. Make the command palette a fast alternative to menus

**Files** · [Command palette](../../apps/editor/src/app/modules/editor/workspace/command-palette/command-palette.ts),
[Editor actions and shortcuts](../../apps/editor/src/app/core/editor/editor-actions.ts),
[object menu](../../apps/editor/src/app/core/editor/editor-object-menu.ts), [workspace navigation](../../apps/editor/src/app/modules/editor/workspace/workspace-navigation.ts).

1. Extend the existing action registry with visible labels, common aliases, location, and disabled reasons. Use the
   same registered action for menu, keyboard, and palette. A query such as “add a box” surfaces **Create Cube**.
2. Offer **Find Object**, **Find Asset**, and **Ask Agent** as explicit results. Show exact context in search results
   and preserve per-pane Back and Forward. Returning from Prop or Animation should restore the previous work area.

~~~ts
{ id: 'create-cube', label: 'Create Cube', aliases: ['add a box'], category: 'Scene' }
~~~

**Done when** · A creator can use the keyboard alone to create, inspect, find a clip, return to Assets, and resume the
previous folder. A direct command wins over an Agent question for an exact command match. A disabled command shows why.

**Resources** · [Editor action registry](../../apps/editor/src/app/core/editor/editor-actions.ts) · [WAI toolbar pattern](https://www.w3.org/WAI/ARIA/apg/patterns/toolbar/)

## 275. Make Assets a browser for usable game content

**Files** · [Assets panel](../../apps/editor/src/app/modules/editor/workspace/assets-panel/),
[editor transport](../../apps/editor/src/app/core/editor/editor-transport.ts),
[virtualized Hierarchy precedent](../../apps/editor/src/app/modules/editor/workspace/scene-entities-panel/scene-entities-panel.ts).

1. Add **Used in This Scene** and **Missing References** views beside the existing folder and project scope. Show
   path, type, usage count, and an explicit **Use**, **Open**, or **Reveal** action according to the asset kind.
2. Virtualize result rows and defer thumbnail generation. Preserve focused row IDs and folder history. Give an Agent
   search result the identical asset card and placement command used by manual browsing.

~~~text
Oak Door  ·  Prop  ·  Used 3 times  ·  Props/Doors
[Place in Scene] [Find Usages]
~~~

**Done when** · A user can locate the model, clip, sound, and UI document that the active scene uses. Filtering
a large catalog keeps keyboard focus and existing rows readable while thumbnails load. Missing references lead to the
authored field that needs repair.

**Resources** · [Existing Assets tests](../../apps/editor/src/app/modules/editor/workspace/assets-panel/assets-panel.spec.ts) · [Godot FileSystem dock](https://docs.godotengine.org/en/stable/getting_started/introduction/first_look_at_the_editor.html)

## 276. Turn the Inspector into a useful object manager

**Files** · [Inspector panel](../../apps/editor/src/app/modules/editor/workspace/inspector-panel/),
[component catalog](../../apps/editor/src/app/core/editor/editor-components.ts),
[authoring numbers](../../apps/editor/src/app/core/editor/authoring-number.ts).

1. Keep an object header, transform, and enabled components consistently ordered. Add **Add Component** and clearly
   named **Open Animation**, **Open UI**, or **Open Script** actions on the relevant subjects. Give empty sections
   one useful next action.
2. Show mixed values, linked Prop overrides, and authored-versus-Play values in place. Keep a numeric field stable
   while typing and give a rejection a nearby correction. Use live previews with one undoable commit for drag edits.

~~~text
West Gate / Instance        [Open Prop Source]
Transform                   Position  X 94.00  Y 18.00  Z -72.00
Components                  Collider · Animator · Interaction
~~~

**Done when** · A creator can add and edit a collider, find its animation, and arrive back at the same selection.
An Agent “show this field” link focuses the existing control. Invalid text or a rejected edit leaves a recoverable draft.

**Resources** · [Godot Inspector](https://docs.godotengine.org/en/stable/tutorials/editor/inspector_dock.html) · [Scene edit lifetime](../../apps/editor/src/app/modules/editor/workspace/scene-editing.service.ts)

## 277. Keep the Editor responsive while work runs

**Files** · [Change feed](../../apps/editor/src/app/core/editor/editor-change-feed.ts),
[Editor service](../../apps/editor/src/app/core/editor/editor.service.ts),
[Agent stream client](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-drawer.service.ts),
[soak tests](../../apps/editor-e2e/authoring-soak.test.mjs).

1. Use Milestone 269 traces to locate slow interactions. Coalesce stream display updates per frame. Avoid rebuilding
   the whole Hierarchy or Inspector for unrelated deltas. Keep stable keys and request only the data a pane needs.
2. Show pending, ready, failed, and cancelled states near the initiating control. Keep selection, navigation, and
   normal edits responsive during safe background work. Scope any busy state to the operation it blocks.

~~~ts
type WorkStatus = 'queued' | 'running' | 'ready' | 'failed' | 'cancelled';
~~~

**Done when** · Selection and asset search meet the feedback budget during streamed answers and thumbnail loading.
An in-progress import or build shows the current step and can be cancelled where the underlying operation supports it.
Record the timings and WebView/native/GPU memory separately.

**Resources** · [Existing change-feed tests](../../apps/editor/src/app/core/editor/editor-change-feed.spec.ts) · [Long animation frame measurement](https://developer.chrome.com/docs/web-platform/long-animation-frames)

## 278. Let creators give the Agent a brief they can correct

**Files** · **new** `apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-task.models.ts`,
[conversation UI](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-conversation.html),
[Agent service](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-drawer.service.ts).

1. Allow a short natural-language request. Offer an editable interpretation with **Goal**, **Targets**, **Keep**, and
   **Done When**. Derive a draft from the request and typed selections. Let the user correct a misunderstanding by
   clicking the relevant field.
2. Add small project-local tasks so follow-ups such as “keep that, but make it slower” refer to a known decision and
   accepted version. Bound retained context. Keep unfinished notes and personal preferences per project, with basic
   clear, inspect, and resume controls. Carry decisions forward only after explicit acceptance.

~~~ts
interface CreationBrief {
    goal: string;
    targets: readonly ScopedTarget[];
    keep: readonly string[];
    doneWhen: readonly PlayCheck[];
}
~~~

**Done when** · “Make this door heavier” can become “slow the West Gate swing to 1.2 s, keep its opening angle, and
check it in Play.” Correcting **Keep** updates the next proposal. Another project's history stays out of the request.

**Resources** · [Agent request and history](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-drawer.service.ts) · [Human–AI correction guidelines](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)

## 279. Let the creator point or mark instead of describing coordinates

**Files** · [Scene viewport](../../apps/editor/src/app/modules/editor/workspace/scene-viewport/scene-viewport.ts),
[viewport picking](../../apps/editor-host/src-tauri/src/viewport_tools/picking.rs),
[Agent target resolver](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-selection-context.ts),
**new** `apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-context-chips.ts`.

1. Add **Pick in Scene** and a bounded two-point region marker for spatial requests. Return a typed world-space
   point, object, or volume from native picking. Display each attachment as a removable chip. Add scene, multiple
   targets, component, asset version, and Play observation references through supported pickers.
2. Add **Use This View** to pin editor camera framing and optionally attach a reviewed image crop. Permit a request
   that has metadata only. Show what the Agent will receive, including draft or Play state and referenced files.

~~~text
“Place three lamps along this wall.”  [Wall · Outer Ward] [Marked span · 8.2 m]
~~~

**Done when** · The creator can point to two endpoints, orbit away, and still see the original marked span attached.
Switching projects invalidates it. Plain asset browsing or Play does not attach private images or whole-project data.

**Resources** · [Scene interaction design](../../designs/editor-viewport/scene-view-interactions.md) · [Scoped inspector context on the host](../../apps/editor-host/src-tauri/src/editor/agent_context.rs)

## 280. Retrieve the facts behind the request

**Files** · [Agent tools](../../crates/authoring-agent/src/tools.rs),
[hybrid knowledge ranking](../../crates/authoring-agent/src/knowledge/hybrid.rs),
[native context](../../apps/editor-host/src-tauri/src/editor/agent_context.rs), [worker](../../apps/authoring-agent/src/main.rs).

1. Resolve exact object IDs, parent paths, components, asset uses, and scene roles from the current Editor and catalog
   first. Add a bounded neighborhood of relevant relationships. Retrieve versioned help and semantic matches for
   terminology such as “checkpoint” using the existing knowledge index.
2. Show where each key fact came from and allow jumping back to the source. Present observed scene facts, retrieved
   documentation, and inferred choices with different labels. Bind results to the active project, scene revision, and
   asset hashes.

~~~text
Observed  Outer Ward / West Gate has Collider and Animator
Help      Animator transition timing
Assumed   “Heavier” refers to swing timing
~~~

**Done when** · A question about one of two gates cites the chosen live object and keeps stale references out. The same
request still yields live facts and keyword help with no model or vector provider connected.

**Resources** · [Existing search tests](../../crates/authoring-agent/tests/hybrid_search.rs) · [Project knowledge and permissions ADR](../../docs/adr/0014-open-weight-assistant-and-mcp.md)

## 281. Resolve uncertainty with a visible choice

**Files** · **new** `crates/authoring-agent/src/intent.rs`,
[session protocol](../../crates/authoring-agent/src/session.rs),
[conversation UI](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-conversation.html).

1. Rank candidates by explicit selection, exact identifiers, alias/path match, current scene, and compatible
   components. For competing targets show up to three concrete choices with **Frame Object**, or **Pick Another**.
2. Ask one question when the choice materially changes the result or widens the edit scope. Proceed to a reversible
   preview with a stated assumption for low-cost style choices. Derive this from competing evidence and scope, rather
   than a confidence score written by the model.

~~~text
“Which gate should require the key?”   [Outer Ward / West Gate] [Practice Room / West Gate]
~~~

**Done when** · “Turn this gate into a checkpoint” uses the explicit target. “Change the West Gate” with two equally
valid candidates asks once and preserves the selected answer for the task. A preference change can be corrected from
the existing brief.

**Resources** · [Human–AI interaction guidelines](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/) · [Existing multi-scene target fixture](../../apps/headless/tests/fixtures/agent-context-workshop/)

## 282. Turn plans into typed proposals with a clear scope

**Files** · **new** `crates/authoring-agent/src/proposal.rs`,
[stream protocol](../../crates/authoring-agent/src/session.rs),
[native session](../../apps/editor-host/src-tauri/src/agent_session.rs),
[Editor command contract](../../crates/engine-core/src/command.rs).

1. Add structured proposal events alongside text answers. Include the goal, snapshot scope, commands chosen from an
   allowlisted engine capability set, expected old values, visible assumptions, and linked “done when” checks.
2. Start with scene-local commands using existing primitives or catalog assets. Validate input size, known commands,
   stable addresses, dependencies, and scope in the host before offering a preview. Show unsupported steps and link to
   their manual workflow. Treat retrieved files and model output as data. The worker has read access and proposes changes.

~~~ts
type ProposedEdit = {target: ScopedTarget; before: FieldValue; after: FieldValue; command: SupportedEdit};
~~~

**Done when** · The host can reject a malformed or cross-project edit and explain it. A valid proposal names exactly
which objects and fields it will change, who owns them, and how the result will be checked. Retrieved content cannot change scope or permissions.

**Resources** · [Agent bundle grants](../../crates/authoring-agent/profiles/game-development-support.json) · [Editor authority and transaction ADR](../../docs/adr/0014-open-weight-assistant-and-mcp.md)

## 283. Preview changes where the creator can see them

**Files** · **new** `apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-change-review.ts`,
[scene edit lifetime](../../apps/editor/src/app/modules/editor/workspace/scene-editing.service.ts),
[native viewport overlays](../../apps/editor-host/src-tauri/src/viewport_interaction/overlays.rs),
[viewport contract](../../crates/bridge/src/viewport.rs).

1. Resolve the proposal against a bounded scratch scene. Render additions and touched objects with labels and a
   **Before / After** toggle at the same camera position. Show field-level differences for rules, audio, and HUD.
2. Offer named variants where a visible decision matters. Let the creator pin one to compare, edit a value, or exclude
   independent changes. Revalidate dependent steps after filtering. Release preview resources on Stop, scene change,
   or project change.

~~~text
Gate timing     Before 0.4 s → After 1.2 s
Keep            Opening angle 90° · gate frame unchanged
[Show in Scene]   [Compare]   [Apply Reviewed Changes]
~~~

**Done when** · Someone can compare two lamp arrangements in the scene, keep one lamp, and discard the preview.
Authored revision, save state, and file hashes remain stable during preview. No unrelated panel has to close.

**Resources** · [Viewport runtime ownership](../../designs/editor-viewport/runtime-and-rendering.md) · [Existing draft review](../../apps/editor/src/app/modules/editor/workspace/workspace-draft-review.ts)

## 284. Apply the reviewed edit with one Undo

**Files** · **new** `apps/editor-host/src-tauri/src/commands/editor/agent_proposal.rs`,
[Editor transactions](../../crates/engine-core/src/editor/transaction.rs),
[Editor service](../../apps/editor/src/app/core/editor/editor.service.ts),
[revision feed](../../apps/editor/src/app/core/editor/editor-change-feed.ts).

1. Apply the approved bounded scene-local operations in the normal command queue under one short transaction.
   Recheck generation, revision, values, and permissions before mutation. On an intervening relevant edit, show
   proposed versus current values to allow review. A rejected operation rolls the transaction back.
2. Store a bounded receipt by request ID so a retry after a lost response returns the existing result. Use one
   Undo for the approved changes and restore selection. Keep asset creation, scripts, publishing, and custom builds as
   clearly invoked workflows. Multi-file adoption needs its own staged publication and recovery gate before enabling it.

~~~rust
let applied = editor.apply_reviewed_scene_batch(request_id, expected_revision, approved_ops)?;
~~~

**Done when** · Editing a gate manually during the preview produces a visible conflict. A retried request creates
no duplicate objects. Failure leaves the scene untouched, success updates the viewport, and Undo restores the state.

**Resources** · [Existing Editor request type](../../crates/engine-core/src/command.rs) · [Transactions and deduplication ADR](../../docs/adr/0014-open-weight-assistant-and-mcp.md)

## 285. Convert “done when” into a Play check

**Files** · [Runtime Inspector](../../apps/editor/src/app/modules/editor/workspace/runtime-inspector/runtime-inspector.ts),
[scene verification](../../apps/editor/src/app/modules/editor/workspace/scene-actions/scene-verification.ts),
[headless replay](../../apps/headless/src/replay.rs), **new** `apps/headless/tests/creation_journey.rs`.

1. Turn an outcome with supported observations into a small check using fixed-step input and engine facts. Show the
   English expectation beside it. Let the user launch **Play From Here** with an Editor-only start and restore normal
   game startup on Stop or export.
2. Record relevant runtime values and input on demand. Link failures to their object or component. Offer **Use This
   Play Moment** to attach the tick, selected entities, relevant events, and optional view to a follow-up request.

~~~text
[Passed] Gate stays closed before key pickup
[Failed] Gate unlocks after key pickup · expected unlocked, observed locked · tick 240
[Show Gate] [Ask About This Failure]
~~~

**Done when** · A creator can reproduce an interaction failure, point the Agent at that moment, apply a proposed fix,
and replay the same check. Reports distinguish passed, failed, cancelled, and unrun results. Play leaves authored data intact.

**Resources** · [Headless replay regression](../../apps/headless/tests/playtrace_replay.rs) · [Editor scene verification](../../apps/editor-host/src-tauri/src/commands/editor/scene_verification.rs)

## 286. Make fixes and handoffs understandable

**Files** · [Problems panel](../../apps/editor/src/app/modules/editor/workspace/problems-panel/editor-problems.ts),
[Agent answer actions](../../apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-answer-actions.ts),
**new** `apps/editor/src/app/modules/editor/workspace/agent-drawer/agent-task-summary.ts`.

1. Bring scene, asset, build, and Play diagnostics into one task-linked view. Show the first actionable cause,
   affected target, and a route to open the field or prepare a fix. Keep evidence and exact build or Play status.
2. Let a creator save or copy a short handoff with goal, approved changes, reasons, known constraints, and remaining
   checks. Preserve it across Editor restart. Persist a preference only after the user accepts it and offer Forget.

~~~text
Changed    West Gate waits for Bronze Key
Verified   Lock and unlock replay passed
Next       Check the pickup prompt on controller
~~~

**Done when** · After reopening the project or changing model, the creator resumes from a short reviewed summary.
An old failure becomes visibly stale when the scene changes. A disclosure shows which context would be sent again.

**Resources** · [Existing Problems panel](../../apps/editor/src/app/modules/editor/workspace/problems-panel/problems-panel.ts) · [Human–AI feedback and correction](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)

## 287. Ship a playable starter workflow that teaches by doing

**Files** · [Project setup](../../apps/editor/src/app/modules/project-setup/project-setup.ts),
[Scene Flow](../../apps/editor/src/app/modules/editor/workspace/scene-flow/),
[Game UI Editor](../../apps/editor/src/app/modules/editor/workspace/ui-editor/),
**new** `tests/fixtures/creation-journey/`.

1. Start from Blank. Offer an optional **First Playable** checklist wired to the existing authoring entry points.
   Use a tiny original room with a key, gate, on-screen prompt, and exit. Offer **Show Me**, **Prepare This Step**,
   and **I’ll Do It** on each task. Only present a rule when the real runtime supports it. Fill any missing generic
   interaction capability with a bounded reusable component or an explicit template workflow before advertising it.
2. Prepare drafts in small steps, with a Play check after each working change. Show why the current step is blocked
   and which existing editor will resolve it. Carry the goal and references from the brief. Provide an export action
   only through the existing validated build path.

~~~text
Room → Player and camera → Key and gate → HUD prompt → Win condition → Export
~~~

**Done when** · A first-time tester can create and export the game using built-in assets and the app's visible controls.
They can replace the gate or change the prompt manually after an Agent step. The exported game uses normal startup,
restart, and input behavior.

**Resources** · [Game creation workflows](../../designs/editor-viewport/game-creation-workflows.md) · [Native Game UI test](../../apps/editor-e2e/game-ui.test.mjs)

## 288. Prove the Editor saves time and earns trust

**Files** · [Windows packaging](../../apps/editor-host/build-windows-release.ps1),
[desktop test harness](../../apps/editor-e2e/desktop.mjs), [release qualification](../../scripts/qualify_release.py),
**new** `project-status/verification/editor-agent-first.md`.

1. Run the same from-blank task manually and with the Agent, alternating order across a small set of first-time and
   experienced testers. Measure completion, time to first Play and exported game, number of clarification turns,
   wrong-target attempts, undo recovery, and interaction latency. Separate workload timing from model response time.
2. Use a deterministic provider for repeatable regression tests and a configured local provider for a packaged smoke
   run. Cover offline help, ambiguity, stale approvals, cancel, editor reopen, cross-project switches, keyboard-only
   use, narrow screens, and real exported execution. Keep test projects, profiles, and logs on D:.
3. Compare against Milestone 269 and prioritize anything making the core journey slower or less clear. Require zero
   wrong-target **applies** in the duplicate-name and stale-state fixtures. Set the release target for time saved using
   the measured baseline and report any tasks that remain faster by hand.

~~~text
Record goal → target → approved edit → verified Play result → export path
~~~

**Done when** · The packaged Editor demonstrates two independent ways to finish the same game. Review and recovery
work when the Agent guesses wrong. Timing, accessibility, and reliability claims point to actual acceptance evidence.

**Resources** · [Windows Authoring E2E setup](../../apps/editor-e2e/README.md) · [Interaction latency measurement](https://web.dev/articles/inp) · [Human–AI evaluation](https://www.microsoft.com/en-us/research/publication/guidelines-for-human-ai-interaction/)
