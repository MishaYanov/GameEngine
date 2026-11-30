# Particle spaces and native example boundary

## Local implementation · 2026-11-28

Local changes on main at base 0c872ca. The Engine owns particle simulation, sprite drawing, and the generic
project-script resolver. Native game rules for Cinder Oath, The Hollow Maze, and Castle Offense and Castle's visor
presentation now live under [native game examples](../../examples/native-game-examples). The example registry depends on
the generic catalog. The standalone compiler defaults to the generic resolver. The existing Windows Editor, Player,
headless runner, and bundled-sample release still select the compatibility registry so native sample projects keep
working.

The Inspector and Particle Designer offer World and Object motion and Up and Down emission. Older scene data with
omitted space keeps its authored birth orientation. New emitters start in World space. Explicit space also controls
sprite alignment. The backup and verification of the live Castle Offense change are on D: under
`Builds/qa/Castle Sheltered Rain`. One project Rust script follows the player and registers nine static shelter boxes.
The particle bank removes drops crossing those boxes. The shipped sprite is an RGBA bake of the supplied BlenderKit
Water shader.

## Verification

- The focused particle authoring and runtime suites passed, including object motion and horizontal-disc rain. A renderer
  test covers alignment with a rotated camera.
- All 28 focused Angular tests passed. The rebuilt native Editor created a World emitter and saved Object/Down through
  Particle Designer.
- The five Castle interior probes had zero indoor rain in the authored project and in the final exported WebAssembly
  run. Exterior samples remained visible. The final standalone Player startup and visor smoke passed.
- Windows host compilation passed. The generic compiler passed 48 tests. The moved native gameplay and presentation
  passed 21 tests. The Dashboard passed 42 tests with the optional full copied-game validation skipped.
- Separate normal dependency trees for the compiler, gameplay catalog, renderer, and runtime contained no example
  packages.
