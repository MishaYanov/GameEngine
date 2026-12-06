<#
.SYNOPSIS
Builds the portable Windows Editor and optionally its installer.

.PARAMETER IncludeDemoProject
Builds the Editor and Player with example gameplay support and includes the
Cinder Oath template in the New Project picker.

.EXAMPLE
.\apps\editor-host\build-windows-release.ps1 -PortableOnly -Offline

.EXAMPLE
.\apps\editor-host\build-windows-release.ps1 -IncludeDemoProject
#>

[CmdletBinding()]
param(
    [string]$OutputDirectory,
    [string]$CargoTargetDirectory,
    [switch]$PortableOnly,
    [switch]$Offline,
    [switch]$IncludeDemoProject
)

$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT)
{
    throw 'Build the Windows Editor on Windows with the x64 MSVC Rust toolchain.'
}

function Invoke-Checked
{
    param([string]$Program, [string[]]$CommandArguments)
    & $Program @CommandArguments
    if ($LASTEXITCODE -ne 0)
    {
        throw "$Program exited with status $LASTEXITCODE."
    }
}

function Assert-CopiedFile
{
    param([string]$ExpectedFile, [string]$CopiedFile)
    if ((Get-FileHash -LiteralPath $ExpectedFile).Hash -ne (Get-FileHash -LiteralPath $CopiedFile).Hash)
    {
        throw "The packaged copy differs from the validated source: $CopiedFile"
    }
}

function Assert-EmbeddedFrontend
{
    param([string]$BrowserDirectory, [string]$Executable)
    $entry = @(Get-ChildItem -LiteralPath $BrowserDirectory -File -Filter 'main-*.js')
    if (!(Test-Path -LiteralPath (Join-Path $BrowserDirectory 'index.html') -PathType Leaf) -or $entry.Count -ne 1)
    {
        throw "Expected an Angular index and entry bundle in $BrowserDirectory"
    }
    # Tauri keeps embedded asset keys as plain strings even when it compresses the contents.
    $binary = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($Executable))
    if ($binary.IndexOf($entry[0].Name, [StringComparison]::Ordinal) -lt 0)
    {
        throw "The frontend entry bundle is missing from $Executable"
    }
}

function Read-EngineHelpFiles
{
    param([string]$RepositoryRoot)
    $manifestPath = Join-Path $RepositoryRoot 'crates/authoring-agent/profiles/engine-help.json'
    $manifest = Get-Content -Raw -LiteralPath $manifestPath | ConvertFrom-Json
    if ($manifest.version -ne 1 -or @($manifest.sources).Count -eq 0 -or @($manifest.sources).Count -gt 32)
    {
        throw "Invalid Engine help manifest: $manifestPath"
    }
    $sources = [ordered]@{}
    $ids = @{}
    foreach ($entry in $manifest.sources)
    {
        if ($entry.id -cnotmatch '^[a-zA-Z0-9._-]{1,128}$' -or $entry.file -cnotmatch '^[a-zA-Z0-9][a-zA-Z0-9._-]*\.md$')
        {
            throw "Invalid Engine help source in: $manifestPath"
        }
        $destination = "engine-help/$($entry.file)"
        if ($ids.ContainsKey($entry.id) -or $sources.Contains($destination))
        {
            throw "Duplicate Engine help source: $($entry.id)"
        }
        $source = Join-Path $RepositoryRoot "docs/$($entry.file)"
        $file = Get-Item -LiteralPath $source
        if ($file.PSIsContainer -or $file.Length -gt 64KB -or ($file.Attributes -band [IO.FileAttributes]::ReparsePoint))
        {
            throw "Engine help source is not a regular Markdown file within the indexing budget: $source"
        }
        $ids[$entry.id] = $true
        $sources[$destination] = $source
    }
    return $sources
}

function Add-TauriResource
{
    param(
        [hashtable]$Map,
        [string]$Source,
        [string]$Destination,
        [string]$StagingDirectory,
        [string]$RepositoryDrive
    )
    # Tauri's resource iterator drops Windows drive prefixes before it resolves sources.
    if ([IO.Path]::GetPathRoot($Source) -ne $RepositoryDrive)
    {
        $staged = Join-Path $StagingDirectory $Destination
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($staged)) | Out-Null
        Copy-Item -LiteralPath $Source -Destination $staged -Recurse
        $Source = $staged
    }
    $Map[$Source.Replace('\', '/')] = $Destination
}

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..\..'))
$targetTriple = 'x86_64-pc-windows-msvc'
$editorName = 'game-engine-editor'
$editorConfigPath = Join-Path $PSScriptRoot 'src-tauri\tauri.conf.json'
$editorConfig = Get-Content -Raw -LiteralPath $editorConfigPath | ConvertFrom-Json
$productName = $editorConfig.productName
$engineHelpFiles = Read-EngineHelpFiles $root
if (!$OutputDirectory)
{
    $run = [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss') + '-' + [Guid]::NewGuid().ToString('N').Substring(0, 8)
    $OutputDirectory = Join-Path $root "target\windows-editor-release\$run"
}
if (!$CargoTargetDirectory)
{
    $CargoTargetDirectory = Join-Path $root 'target\windows-editor-cargo'
}
$output = [IO.Path]::GetFullPath($OutputDirectory)
$cargoTarget = [IO.Path]::GetFullPath($CargoTargetDirectory)
$repositoryDrive = [IO.Path]::GetPathRoot($root)
$resourceStaging = Join-Path $root ('target\windows-editor-resources-' + [Guid]::NewGuid().ToString('N'))
if (Test-Path -LiteralPath $output)
{
    throw "Choose a new release output directory: $output"
}

$frontend = Join-Path $root 'apps/editor'
$cli = Join-Path $frontend 'node_modules/@tauri-apps/cli/tauri.js'
if (!(Test-Path -LiteralPath $cli -PathType Leaf))
{
    throw 'Install locked frontend dependencies with npm ci in apps/editor before building the release.'
}
if (!$PortableOnly)
{
    $dashboard = Join-Path $root 'apps/admin-dashboard'
    $dashboardCli = Join-Path $dashboard 'node_modules/@tauri-apps/cli/tauri.js'
    if (!(Test-Path -LiteralPath $dashboardCli -PathType Leaf))
    {
        throw 'Install locked frontend dependencies with npm ci in apps/admin-dashboard before building the installer.'
    }
}

[IO.Directory]::CreateDirectory($output) | Out-Null
$previousTarget = $env:CARGO_TARGET_DIR
$previousOffline = $env:CARGO_NET_OFFLINE
$previousDashboardExe = $env:GAME_ENGINE_ADMIN_BUNDLE_EXE
$env:CARGO_TARGET_DIR = $cargoTarget
if ($Offline)
{
    # This setting controls Cargo. Tauri can provision its own installer tools.
    $env:CARGO_NET_OFFLINE = 'true'
}

Push-Location -LiteralPath $root
try
{
    $cargoArguments = @('build', '--locked', '--release', '--target', $targetTriple, '-p', 'game', '-p', 'compiler', '-p', 'authoring-agent-worker')
    if ($IncludeDemoProject)
    {
        $cargoArguments += @('--features', 'game/native-examples,compiler/native-examples')
    }
    Invoke-Checked 'cargo' $cargoArguments
    $buildDirectory = Join-Path $cargoTarget "$targetTriple\release"
    $player = Join-Path $buildDirectory 'game.exe'
    $agentFiles = [ordered]@{
        'authoring-agent-worker.exe' = Join-Path $buildDirectory 'authoring-agent-worker.exe'
        'bundle.json' = Join-Path $root 'crates/authoring-agent/profiles/game-development-support.json'
    }
    foreach ($relative in $engineHelpFiles.Keys)
    {
        $agentFiles[$relative] = $engineHelpFiles[$relative]
    }

    if ($IncludeDemoProject)
    {
        $sampleManifest = Join-Path $root 'projects\cinder-oath\project.json'
        $sampleStaging = Join-Path $output 'sample-staging'
        [IO.Directory]::CreateDirectory($sampleStaging) | Out-Null
        Invoke-Checked (Join-Path $buildDirectory 'compiler.exe') @('--stage', $sampleManifest, $sampleStaging)
        $sampleTitle = (Get-Content -Raw -LiteralPath $sampleManifest | ConvertFrom-Json).name
        $sample = Join-Path $sampleStaging $sampleTitle
    }

    $frontendOutput = Join-Path $output 'frontend'
    Push-Location -LiteralPath $frontend
    try
    {
        Invoke-Checked 'npm.cmd' @('run', 'build', '--', '--output-path', $frontendOutput)
    }
    finally
    {
        Pop-Location
    }

    $resources = @{ }
    Add-TauriResource $resources $player 'release/player/game.exe' $resourceStaging $repositoryDrive
    if ($IncludeDemoProject)
    {
        Add-TauriResource $resources $sample 'release/samples/cinder-oath' $resourceStaging $repositoryDrive
    }
    foreach ($relative in $agentFiles.Keys)
    {
        $agentFile = $agentFiles[$relative]
        if (!(Test-Path -LiteralPath $agentFile -PathType Leaf))
        {
            throw "The Agent release file is missing: $agentFile"
        }
        Add-TauriResource $resources $agentFile "release/agent/$relative" $resourceStaging $repositoryDrive
    }
    $overlay = Join-Path $output 'tauri-release.json'
    $config = @{
        mainBinaryName = $editorName
        build = @{
            beforeBuildCommand = $null
            # A single Windows drive path can be parsed as a URL. The list embeds local assets.
            frontendDist = @((Join-Path $frontendOutput 'browser').Replace('\', '/'))
        }
        bundle = @{
            resources = $resources
            useLocalToolsDir = $true
        }
    }

    # Select the bundled Player in both profiles. The demo profile also registers example games.
    $editorFeatures = 'custom-protocol'
    if ($IncludeDemoProject)
    {
        $editorFeatures += ',native-examples'
        $productName = 'Game Engine with Demo Projects'
        $config.productName = $productName
        $config.identifier = 'com.gameengine2.editor.demo'
    }
    $bundleArguments = @('build', '--ci', '--target', $targetTriple, '--config', $overlay, '--features', $editorFeatures)
    if ($PortableOnly)
    {
        $bundleArguments += '--no-bundle'
    }
    else
    {
        $dashboardFrontend = Join-Path $output 'dashboard-frontend'
        $dashboardOverlay = Join-Path $output 'tauri-dashboard-release.json'
        $dashboardConfig = @{
            build = @{
                beforeBuildCommand = $null
                frontendDist = @((Join-Path $dashboardFrontend 'browser').Replace('\', '/'))
            }
        } | ConvertTo-Json -Depth 5
        [IO.File]::WriteAllText($dashboardOverlay, $dashboardConfig,[Text.UTF8Encoding]::new($false))
        Push-Location -LiteralPath $dashboard
        try
        {
            Invoke-Checked 'npm.cmd' @('run', 'build', '--', '--output-path', $dashboardFrontend)
            Invoke-Checked 'node' @($dashboardCli, 'build', '--ci', '--target', $targetTriple, '--config', $dashboardOverlay,
            '--features', 'desktop', '--no-bundle', '--', '--locked')
        }
        finally
        {
            Pop-Location
        }
        $dashboardExe = Join-Path $buildDirectory 'engine-admin.exe'
        if (!(Test-Path -LiteralPath $dashboardExe -PathType Leaf))
        {
            throw 'The Admin Dashboard release executable was not built.'
        }
        Assert-EmbeddedFrontend (Join-Path $dashboardFrontend 'browser') $dashboardExe
        $env:GAME_ENGINE_ADMIN_BUNDLE_EXE = $dashboardExe
        $config.bundle.windows = @{
            nsis = @{ installerHooks = (Join-Path $PSScriptRoot 'installer-hooks.nsh').Replace('\', '/') }
        }
        $bundleArguments += @('--bundles', 'nsis')
    }
    $bundleArguments += @('--', '--locked')
    [IO.File]::WriteAllText($overlay, ($config | ConvertTo-Json -Depth 7),[Text.UTF8Encoding]::new($false))
    Push-Location -LiteralPath $PSScriptRoot
    try
    {
        Invoke-Checked 'node' (@($cli) + $bundleArguments)
    }
    finally
    {
        Pop-Location
    }

    $editorExe = Join-Path $buildDirectory "$editorName.exe"
    Assert-EmbeddedFrontend (Join-Path $frontendOutput 'browser') $editorExe
    $builtResources = Join-Path $buildDirectory 'release'
    Assert-CopiedFile $player (Join-Path $builtResources 'player\game.exe')
    foreach ($relative in $agentFiles.Keys)
    {
        Assert-CopiedFile $agentFiles[$relative] (Join-Path $builtResources "agent/$relative")
    }
    if ($IncludeDemoProject)
    {
        foreach ($file in Get-ChildItem -LiteralPath $sample -File -Recurse)
        {
            $relative = $file.FullName.Substring($sample.Length + 1)
            Assert-CopiedFile $file.FullName (Join-Path $builtResources "samples\cinder-oath\$relative")
        }
    }

    $portable = Join-Path $output 'Editor'
    $portablePlayer = Join-Path $portable 'release/player'
    [IO.Directory]::CreateDirectory($portablePlayer) | Out-Null
    Copy-Item -LiteralPath $editorExe -Destination $portable
    Copy-Item -LiteralPath $player -Destination $portablePlayer
    foreach ($relative in $agentFiles.Keys)
    {
        $destination = Join-Path $portable "release/agent/$relative"
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
        Copy-Item -LiteralPath $agentFiles[$relative] -Destination $destination
        Assert-CopiedFile $agentFiles[$relative] $destination
    }
    if ($IncludeDemoProject)
    {
        $portableSamples = Join-Path $portable 'release/samples'
        [IO.Directory]::CreateDirectory($portableSamples) | Out-Null
        Copy-Item -LiteralPath $sample -Destination (Join-Path $portableSamples 'cinder-oath') -Recurse
    }
    $profile = if ($IncludeDemoProject)
    {
        'with demo project'
    }
    else
    {
        'engine only'
    }
    Write-Output "Windows Editor profile: $profile"
    Write-Output "Windows Editor: $portable"

    if (!$PortableOnly)
    {
        $installerName = "${productName}_$( $editorConfig.version )_x64-setup.exe"
        $installerDirectory = Join-Path $buildDirectory 'bundle\nsis'
        $bundledInstaller = Join-Path $installerDirectory $installerName
        if (!(Test-Path -LiteralPath $bundledInstaller -PathType Leaf))
        {
            throw "The Tauri NSIS build did not produce $installerName."
        }
        $installer = Join-Path $output $installerName
        Copy-Item -LiteralPath $bundledInstaller -Destination $installer
        Write-Output "Windows Editor installer: $installer"
    }
}
finally
{
    Pop-Location
    $env:CARGO_TARGET_DIR = $previousTarget
    $env:CARGO_NET_OFFLINE = $previousOffline
    $env:GAME_ENGINE_ADMIN_BUNDLE_EXE = $previousDashboardExe
    if (Test-Path -LiteralPath $resourceStaging -PathType Container)
    {
        $staged = Get-Item -LiteralPath $resourceStaging
        if ($staged.FullName -eq $resourceStaging -and
            !($staged.Attributes -band [IO.FileAttributes]::ReparsePoint))
        {
            Remove-Item -LiteralPath $staged.FullName -Recurse -Force
        }
    }
}
