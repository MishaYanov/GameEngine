# Windows Editor desktop tests

These tests launch the portable Windows Editor, copy its packaged Cinder Oath sample, and use an isolated WebView2
profile. They verify the embedded production frontend and the real editor runtime. The source sample, user projects, and
normal Editor profile are outside the fixture.

Build the portable Editor with the repository's Windows release script. In PowerShell from the repository, set the two
paths and run the ordinary suite serially.

```powershell
$env:GAME_ENGINE_EDITOR_E2E_PACKAGE = 'D:\Builds\editor\Authoring Release 2\Editor'
$env:GAME_ENGINE_EDITOR_E2E_ROOT = 'D:\Editor QA\authoring'
node.exe --test --test-concurrency=1 apps/editor-e2e/authoring.test.mjs apps/editor-e2e/native-viewport.test.mjs
```

The Node.js runtime must provide built-in Fetch, WebSocket, and the native test runner. The native pointer case uses
Python 3. Set `GAME_ENGINE_EDITOR_E2E_PYTHON` if Python is outside PATH. It sends Win32 client-coordinate messages to
the validated fixture viewport and checks its native selection, one-axis movement, and Undo. An SDK is optional. Set
`GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH` to the installed Vulkan SDK Bin directory containing
`VkLayer_screenshot.json` to also inspect actual renderer pixels for occlusion and grid depth.

Most authoring operations use mouse and keyboard events delivered to the WebView. Native calls read state and prepare
fixtures. The standalone export test supplies its test directory directly to the packaged build command. The Angular
workspace test checks that the menu opens the Windows folder chooser. The desktop test verifies the output executable
and a soundtrack by hash.

For longer verification use the same package and isolated output root.

```powershell
$env:GAME_ENGINE_EDITOR_E2E_SOAK_SECONDS = '600'
node.exe --test --test-concurrency=1 apps/editor-e2e/authoring-soak.test.mjs
```

One fixture repeats two scene transitions, asset search, native Animation preview, and Play/Stop at four window sizes.
Its `cycles.jsonl` tracks elapsed time, confirmed switch times, and samples of editor process working set and WebView
JavaScript heap. The native working set excludes the browser and GPU process. The same fixture verifies that its
authored scene document stays unchanged.

The fixture directory contains its project copy and native logs. Visual cases save selected evidence. Failures also
attempt to save a WebView screenshot and text snapshot.

## Record and replay a world boundary route

Use the authoring package and isolated output paths above with an external Greatwood manifest.

```powershell
$env:GAME_ENGINE_WORLD_FIXTURE = 'D:\Builds\games\Greatwood Streamed Forest\project.json'
node.exe --test --test-concurrency=1 apps/editor-e2e/world-route.test.mjs
```

This case exports a disposable copy of the project, records native keyboard input in the exported Player, and
replays the movement segment by fixed-step tick in Editor Play. The test checks that E03 loads before the actor
crosses into it, F03 retires beyond its release distance, and the actor stays grounded in the original Play run.
The two native test windows need foreground focus during their respective movement segments. A separate Play
run temporarily removes the copied E03 file, checks the cell error, and restores the file before retrying.
If Windows prevents focus from moving between the Player and Editor, set
`GAME_ENGINE_WORLD_ROUTE_RECORDING` to the absolute path of a previous report with
a complete Player trace. The run verifies the fixture hash and replays that trace
in one Editor test window.
Open `world-route-report.json` for both traces and the failed-cell event.

## Greatwood timings and resource use

Run native qualification with the same external Greatwood project for both Editor builds. The test copies the
fixture once and opens a fresh isolated Editor process for each trial. Separate first visits from repeated visits
in that process. Windows filesystem caching remains enabled.

```powershell
$env:GAME_ENGINE_EDITOR_E2E_PACKAGE = 'D:\Builds\editor\Greatwood World Authoring\Editor'
$env:GAME_ENGINE_EDITOR_E2E_ROOT = 'D:\Builds\qa\Greatwood World Authoring\qualification'
$env:GAME_ENGINE_WORLD_FIXTURE = 'D:\Builds\games\Greatwood Streamed Forest\project.json'
$env:GAME_ENGINE_WORLD_QUALIFICATION_RUNS = '3'
node.exe --test --test-concurrency=1 apps/editor-e2e/world-load-qualification.test.mjs
```

Run the same command with the other portable Editor path. For an older Editor without route telemetry, set
`GAME_ENGINE_WORLD_QUALIFICATION_PHASE=loads` for both comparisons. Clear that variable for the full test.
The JSON report groups raw measurements and p50/p95 by executable, fixture, and visit type. It identifies the
Hierarchy highlight timing, first presented native frame, longest sampled WebView animation gap, sampled GPU
frame duration near the boundary, Editor working set, WebView heap, and retained logical GPU scene bytes.
Only the default run measures the boundary twice per trial. Native GPU timestamps may be unavailable on some devices.

The report matches native scene-load log timings against the presented request ID. Use the largest repeatable
native phase to identify whether CPU preparation, waiting for the viewport, GPU preparation, or presentation dominates.

A separate acceptance case creates a small project, authors both cells, goes through the Agent review and Undo,
replays the crossing, reopens the project, verifies the exported scene and trail files, and starts the packaged Player.

```powershell
$env:GAME_ENGINE_WORLD_CREATION_QUALIFICATION = '1'
node.exe --test --test-concurrency=1 apps/editor-e2e/world-creation-qualification.test.mjs
```
