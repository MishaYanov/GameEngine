# Run with PowerShell 7 from the checkout root. The destination must be new.
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$root = Join-Path (Get-Location) 'target/two-room-a'
if (Test-Path -LiteralPath $root) { throw "Expected a new test directory at $root" }
Get-PSDrive D
$env:CARGO_TARGET_DIR = Join-Path $root 'build'
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:ENGINE_LOG_DIR = Join-Path $root 'logs'
$env:TEMP = $env:TMP = Join-Path $root 'tmp'
python -B examples/two-room/prepare.py
$env:CI = 'true'
Push-Location apps/editor
try {
    node node_modules/@angular/cli/bin/ng.js build editor --configuration production --output-path "$root/engine/apps/editor/dist/editor"
} finally { Pop-Location }
Push-Location "$root/engine"
try {
    cargo build --offline --locked -p game -p compiler -p engine-headless -p app --features app/custom-protocol
    cargo test --offline --locked -p two-room
    cargo test --offline --locked -p engine-core --test game_progress_api --test gameplay_modules_api
} finally { Pop-Location }
node examples/two-room/verify.mjs
