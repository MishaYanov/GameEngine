[CmdletBinding()]
param(
    [ValidateSet('Core', 'Release', 'Foreground')][string]$Suite = 'Core',
    [string]$ScratchParent = 'D:\EditorDesktopQA',
    [ValidatePattern('^[a-zA-Z0-9_-]{1,64}$')][string]$RunId = [Guid]::NewGuid().ToString('N'),
    [string]$PackageDirectory,
    [string]$ReportDirectory,
    [switch]$Demo,
    [switch]$RequireClean,
    [switch]$CleanupOnly,
    [string]$HeadlessExecutable = $env:GAME_ENGINE_EDITOR_E2E_HEADLESS
)

$ErrorActionPreference = 'Stop'
$repo = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$parent = [IO.Path]::GetFullPath($ScratchParent)
$root = Join-Path $parent "editor-ui-$RunId"
$marker = Join-Path $root '.editor-ui-run'
if ([IO.Path]::GetPathRoot($parent) -ine 'D:\' -or $parent -ieq 'D:\') {
    throw 'Select a dedicated scratch parent on D:.'
}

function Invoke-Checked([string]$Program, [string[]]$Arguments) {
    & $Program @Arguments
    if ($LASTEXITCODE -ne 0) {
        throw "$Program exited with status $LASTEXITCODE."
    }
}

function Assert-NoDirectoryRedirect([string]$Path) {
    for ($item = [IO.DirectoryInfo]::new($Path); $null -ne $item; $item = $item.Parent) {
        if ($item.Exists -and ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
            throw "Redirected directory is outside the run's ownership: $($item.FullName)"
        }
    }
}

function Remove-Run {
    if (!(Test-Path -LiteralPath $root)) { return }
    Assert-NoDirectoryRedirect $root
    if ((Resolve-Path -LiteralPath $root).ProviderPath -ine $root -or
        !(Test-Path -LiteralPath $marker -PathType Leaf) -or
        (Get-Content -LiteralPath $marker -Raw) -cne $root) {
        throw "Could not prove ownership of the run directory: $root"
    }
    foreach ($link in Get-ChildItem -LiteralPath $root -Recurse -Force -Attributes ReparsePoint) {
        Remove-Item -LiteralPath $link.FullName -Force
    }
    Remove-Item -LiteralPath $root -Recurse -Force
    if (Test-Path -LiteralPath $root) { throw "Run directory still exists: $root" }
}

function Get-PackageHashes([string]$Path) {
    Assert-NoDirectoryRedirect $Path
    if (!(Test-Path -LiteralPath (Join-Path $Path 'game-engine-editor.exe') -PathType Leaf) -or
        !(Test-Path -LiteralPath (Join-Path $Path 'release\player\game.exe') -PathType Leaf)) {
        throw "Expected the portable Editor and bundled Player in $Path"
    }
    $files = @(Get-ChildItem -LiteralPath $Path -Recurse -Force)
    if ($files | Where-Object { $_.Attributes -band [IO.FileAttributes]::ReparsePoint }) {
        throw 'Portable package contains a redirected entry.'
    }
    $result = [ordered]@{}
    foreach ($file in $files | Where-Object { !$_.PSIsContainer } | Sort-Object FullName) {
        $key = [IO.Path]::GetRelativePath($Path, $file.FullName).Replace('\', '/')
        $result[$key] = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash
    }
    return $result
}

if ($CleanupOnly) {
    Remove-Run
    return
}

$started = [DateTime]::UtcNow
$report = [ordered]@{
    revision = $null; dirtySource = $null; suite = $Suite; profile = $(if ($Demo) { 'demo' } else { 'standard' })
    packageOrigin = $(if ($PackageDirectory) { 'provided' } else { 'built' })
    passed = $false; startedUtc = $started.ToString('o'); files = $null; error = $null; cleaned = $false
}
$tempReport = $false
$created = $false
$sessionGate = $null
$ownsSession = $false
$original = @{}
if ($ReportDirectory) {
    $results = [IO.Path]::GetFullPath($ReportDirectory)
    Assert-NoDirectoryRedirect $results
    if ((Test-Path -LiteralPath $results) -or $results -ieq $root -or
        $results.StartsWith("$root\", [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Choose a fresh report directory outside the disposable run.'
    }
    [IO.Directory]::CreateDirectory($results) | Out-Null
} else {
    $results = Join-Path $root 'results'
    $tempReport = $true
}

Push-Location -LiteralPath $repo
try {
    if ($PSVersionTable.PSVersion.Major -lt 7 -or (Get-Process -Id $PID).SessionId -eq 0 -or ![Environment]::UserInteractive) {
        throw 'Use PowerShell 7 in a signed-in Windows desktop session.'
    }
    $sessionGate = [Threading.Mutex]::new($false, 'Local\GameEngineEditorDesktopE2E')
    try { $ownsSession = $sessionGate.WaitOne(0) }
    catch [Threading.AbandonedMutexException] { $ownsSession = $true }
    if (!$ownsSession) { throw 'Another Editor qualification run owns this Windows desktop session.' }
    if ((Get-PSDrive -Name D).Free -lt 25GB) { throw 'Windows Editor qualification requires 25 GiB free on D:.' }
    if (Test-Path -LiteralPath $root) { throw "Run directory already exists: $root" }
    Assert-NoDirectoryRedirect $parent
    $revision = & git rev-parse HEAD
    if ($LASTEXITCODE -ne 0 -or $revision -cnotmatch '^[0-9a-f]{40}$') { throw 'Could not identify the source revision.' }
    $report.revision = $revision
    $status = @(git status --porcelain)
    if ($LASTEXITCODE -ne 0) { throw 'Could not inspect the source checkout.' }
    $report.dirtySource = $status.Count -ne 0
    if ($RequireClean -and $report.dirtySource) { throw 'The CI checkout must be clean before building.' }
    if ($Suite -eq 'Foreground' -and (!$HeadlessExecutable -or
        ![IO.Path]::IsPathFullyQualified($HeadlessExecutable) -or
        !(Test-Path -LiteralPath $HeadlessExecutable -PathType Leaf))) {
        throw 'Foreground requires an absolute path to the headless executable via -HeadlessExecutable or GAME_ENGINE_EDITOR_E2E_HEADLESS.'
    }

    $vulkan = $env:VULKAN_SDK
    if (!$vulkan -or !(Test-Path -LiteralPath (Join-Path $vulkan 'Bin\VkLayer_screenshot.json') -PathType Leaf)) {
        throw 'Set VULKAN_SDK to the Windows Vulkan SDK containing VkLayer_screenshot.json.'
    }
    $webview = Get-ItemProperty -Path @(
        'HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\*'
        'HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\*'
        'HKCU:\SOFTWARE\Microsoft\EdgeUpdate\Clients\*'
    ) -ErrorAction SilentlyContinue | Where-Object { $_.name -like '*WebView2 Runtime*' -and $_.pv -and $_.pv -ne '0.0.0.0' }
    if (!$webview) { throw 'Install the Microsoft Edge WebView2 Runtime on the Windows worker.' }
    foreach ($program in 'node.exe','python.exe') { Get-Command $program -ErrorAction Stop | Out-Null }
    Invoke-Checked 'node.exe' @('-e', "if (!RegExp.escape || !globalThis.WebSocket) process.exit(1)")
    if (!$PackageDirectory) {
        foreach ($program in 'git.exe','cargo.exe','rustc.exe','npm.cmd') { Get-Command $program -ErrorAction Stop | Out-Null }
    }

    [IO.Directory]::CreateDirectory($root) | Out-Null
    [IO.File]::WriteAllText($marker, $root)
    $created = $true
    $temp = Join-Path $root 'temp'
    $testRoot = Join-Path $root 'desktop'
    $envSettings = @{
        TEMP = $temp; TMP = $temp; CI = 'true'; PYTHONDONTWRITEBYTECODE = '1'
        APPDATA = (Join-Path $root 'appdata'); LOCALAPPDATA = (Join-Path $root 'local')
        ENGINE_LOG_DIR = (Join-Path $root 'logs')
        npm_config_cache = (Join-Path $root 'npm'); NODE_COMPILE_CACHE = (Join-Path $root 'node-cache')
        CARGO_HOME = (Join-Path $root 'cargo-home'); CARGO_INCREMENTAL = '0'
        GAME_ENGINE_EDITOR_E2E_ROOT = $testRoot; GAME_ENGINE_EDITOR_E2E_STRICT = '1'
        GAME_ENGINE_EDITOR_E2E_VULKAN_LAYER_PATH = (Join-Path $vulkan 'Bin')
        GAME_ENGINE_EDITOR_E2E_DEMO = $(if ($Demo) { '1' } else { '0' })
        GAME_ENGINE_EDITOR_E2E_STOCK_FIXTURE = $(if (!$Demo) { Join-Path $repo 'projects\cinder-oath' })
        GAME_ENGINE_EDITOR_E2E_SOAK_SECONDS = $(if ($Suite -eq 'Release') { '600' })
    }
    if ($Suite -eq 'Foreground') {
        $envSettings.GAME_ENGINE_EDITOR_E2E_HEADLESS = $HeadlessExecutable
        $envSettings.GAME_ENGINE_WORLD_CREATION_QUALIFICATION = '1'
        $envSettings.GAME_ENGINE_EDITOR_E2E_ALLOW_FOCUS_WAIT = '1'
    }
    foreach ($entry in $envSettings.GetEnumerator()) {
        $original[$entry.Key] = [Environment]::GetEnvironmentVariable($entry.Key, 'Process')
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
    foreach ($folder in $temp, $testRoot, $results, $env:APPDATA, $env:LOCALAPPDATA, $env:ENGINE_LOG_DIR) {
        [IO.Directory]::CreateDirectory($folder) | Out-Null
    }

    if ($PackageDirectory) {
        $package = (Resolve-Path -LiteralPath $PackageDirectory).ProviderPath
    } else {
        $source = Join-Path $root 'source'
        $inputs = @(git -c core.quotepath=false ls-files --cached --others --exclude-standard | Sort-Object -Unique)
        if ($LASTEXITCODE -ne 0) { throw 'Could not enumerate source files.' }
        foreach ($relative in $inputs) {
            $from = Join-Path $repo $relative
            if (!(Test-Path -LiteralPath $from -PathType Leaf)) { continue }
            $to = Join-Path $source $relative
            [IO.Directory]::CreateDirectory((Split-Path -Parent $to)) | Out-Null
            [IO.File]::Copy($from, $to)
        }
        Push-Location -LiteralPath (Join-Path $source 'apps\editor')
        try { Invoke-Checked 'npm.cmd' @('ci', '--no-audit', '--no-fund') }
        finally { Pop-Location }
        $release = Join-Path $root 'package'
        & (Join-Path $source 'apps\editor-host\build-windows-release.ps1') -PortableOnly -IncludeDemoProject:$Demo -OutputDirectory $release -CargoTargetDirectory (Join-Path $root 'cargo')
        $package = Join-Path $release 'Editor'
    }

    $report.files = Get-PackageHashes $package
    $env:GAME_ENGINE_EDITOR_E2E_PACKAGE = $package
    try {
        Invoke-Checked 'node.exe' @((Join-Path $PSScriptRoot 'run-required.mjs'), $Suite, $results)
    } finally {
        if (($report.files | ConvertTo-Json -Compress) -cne ((Get-PackageHashes $package) | ConvertTo-Json -Compress)) {
            throw 'The Editor payload changed during qualification.'
        }
    }
    $report.passed = $true
} catch {
    $report.error = $_.Exception.Message
} finally {
    foreach ($entry in $original.GetEnumerator()) {
        [Environment]::SetEnvironmentVariable($entry.Key, $entry.Value, 'Process')
    }
    Pop-Location
    if ($created) {
        try { Remove-Run }
        catch {
            $report.passed = $false
            $report.error = (@($report.error, $_.Exception.Message) -ne $null) -join ' / '
        }
    }
    if ($ownsSession) { $sessionGate.ReleaseMutex() }
    if ($sessionGate) { $sessionGate.Dispose() }
    $report.cleaned = !$created -or !(Test-Path -LiteralPath $root)
    $report.completedUtc = [DateTime]::UtcNow.ToString('o')
    if (!$tempReport) {
        if (!(Test-Path -LiteralPath (Join-Path $results 'junit.xml'))) {
            $message = [Security.SecurityElement]::Escape([string]$report.error)
            $xml = '<testsuite name="Windows Editor" tests="1" failures="1"><testcase name="Preflight or build"><failure>' + $message + '</failure></testcase></testsuite>'
            [IO.File]::WriteAllText((Join-Path $results 'junit.xml'), $xml)
        }
        $report | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath (Join-Path $results 'summary.json') -Encoding UTF8
    }
    Write-Output ($report | ConvertTo-Json -Depth 5 -Compress)
}
if (!$report.passed) { throw $report.error }
