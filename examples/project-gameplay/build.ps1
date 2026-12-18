# PowerShell 7.4+, from the engine checkout. All generated outputs stay under target.
param([switch]$All)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Get-PSDrive D
$root = Join-Path (Get-Location) 'target/stock-modules'
New-Item -ItemType Directory -Force "$root/tmp","$root/stock" | Out-Null
$env:TEMP = $env:TMP = "$root/tmp"
$env:CARGO_TARGET_DIR = "$root/cargo"
$env:CARGO_INCREMENTAL = '0'
$env:CARGO_PROFILE_DEV_DEBUG = '0'
$env:ENGINE_LOG_DIR = "$root/logs"
$env:CI = 'true'

Push-Location apps/editor
try {
    node node_modules/@angular/cli/bin/ng.js build editor --configuration production --output-path "$root/editor"
    if ($All) {
        node node_modules/@angular/cli/bin/ng.js build design --configuration development --output-path "$root/design"
    }
} finally { Pop-Location }
$env:TAURI_CONFIG = '{"build":{"frontendDist":"../../../target/stock-modules/editor/browser"}}'
$hosts = @('app', 'game', 'compiler', 'engine-headless')
if ($All) {
    cargo build --workspace --offline --locked --features app/custom-protocol
    Push-Location apps/admin-dashboard
    try {
        node node_modules/@angular/cli/bin/ng.js build admin-dashboard --configuration production --output-path "$root/admin-dashboard"
    } finally { Pop-Location }
    $editorConfig = $env:TAURI_CONFIG
    try {
        $env:TAURI_CONFIG = '{"build":{"frontendDist":"../../../target/stock-modules/admin-dashboard/browser"}}'
        cargo build --offline --locked -p engine-admin --features desktop,custom-protocol
    } finally { $env:TAURI_CONFIG = $editorConfig }
    $hosts += 'engine-admin', 'authoring-agent-worker'
} else {
    cargo build --offline --locked -p compiler -p engine-headless -p game -p app --features app/custom-protocol
}
# Cargo test can replace app.exe with a development build. Freeze the verified set together.
foreach ($hostName in $hosts) {
    Copy-Item -LiteralPath "$root/cargo/debug/$hostName.exe" -Destination "$root/stock/"
}
