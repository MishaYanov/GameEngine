<#
.SYNOPSIS
Builds the portable Windows Editor and optionally its installer.

.PARAMETER CargoTargetDirectory
Reuse a Cargo target directory across builds. Defaults to CARGO_TARGET_DIR
when set. Otherwise the release owns and cleans its temporary Cargo output.

.PARAMETER IncludeDemoProject
Builds the Editor and Player with example gameplay support and includes the
Cinder Oath template in the New Project picker.

.PARAMETER AutoVersion
Add the Git commit count to the configured patch version. Use ReleaseVersion
instead when a CI system supplies a monotonically increasing version.

.PARAMETER UpdateChannel
Absolute local folder or HTTPS directory holding latest.json and objects/.
Pair with UpdateCertificateThumbprint to sign metadata and embed a public
RSA key. Copy the contents of the generated channel folder separately.
The build never publishes. Leave these unset to disable network updates.

.PARAMETER TemplateDirectory
Optional directory of .worldblueprint.json or .gameblueprint.json files
to publish as downloads in the signed channel.

.PARAMETER AssetPackDirectory
Optional, curated directory of .glb, .png and .wav files offered separately
from the core update. Only direct children are considered.

.PARAMETER CodeSigningThumbprint
Optional Authenticode certificate in CurrentUser\My. The update channel
can use a separate RSA certificate in the same store.

.PARAMETER ReleaseNotes
Plain text shown in the launcher and carried by the signed metadata.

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
    [switch]$IncludeDemoProject,
    [switch]$AutoVersion,
    [string]$ReleaseVersion,
    [string]$ReleaseNotes,
    [string]$UpdateChannel,
    [string]$UpdateCertificateThumbprint,
    [string]$CodeSigningThumbprint,
    [string]$TemplateDirectory,
    [string]$AssetPackDirectory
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
. (Join-Path $PSScriptRoot 'updates/release.ps1')
. (Join-Path $PSScriptRoot 'release-workspace.ps1')
$targetTriple = 'x86_64-pc-windows-msvc'
$editorName = 'game-engine-editor'
$editorConfigPath = Join-Path $PSScriptRoot 'src-tauri\tauri.conf.json'
$editorConfig = Get-Content -Raw -LiteralPath $editorConfigPath | ConvertFrom-Json
$editorConfig.version = Get-EngineReleaseVersion $root $editorConfig.version $ReleaseVersion -Auto:$AutoVersion
$channelProfile = if ($IncludeDemoProject) { 'demo-x64' } else { 'standard-x64' }
if (!$ReleaseNotes) { $ReleaseNotes = "Game Engine $($editorConfig.version) · $channelProfile" }
if ([bool]$UpdateChannel -ne [bool]$UpdateCertificateThumbprint -or (($TemplateDirectory -or $AssetPackDirectory) -and !$UpdateChannel))
{
    throw 'Configure UpdateChannel and UpdateCertificateThumbprint together to stage a signed update.'
}
if ($TemplateDirectory) { $TemplateDirectory = (Resolve-Path -LiteralPath $TemplateDirectory).Path }
if ($AssetPackDirectory) { $AssetPackDirectory = (Resolve-Path -LiteralPath $AssetPackDirectory).Path }
$signer = if ($CodeSigningThumbprint) { Get-EngineReleaseCertificate $CodeSigningThumbprint }
$updateKey = $null
$productName = $editorConfig.productName
$engineHelpFiles = Read-EngineHelpFiles $root
if (!$OutputDirectory)
{
    $run = [DateTime]::UtcNow.ToString('yyyyMMdd-HHmmss') + '-' + [Guid]::NewGuid().ToString('N').Substring(0, 8)
    $OutputDirectory = Join-Path $root "target\windows-editor-release\$run"
}
if (!$CargoTargetDirectory) { $CargoTargetDirectory = $env:CARGO_TARGET_DIR }
$output = [IO.Path]::GetFullPath($OutputDirectory)
$cargoTarget = if ($CargoTargetDirectory) { [IO.Path]::GetFullPath($CargoTargetDirectory) }
$repositoryDrive = [IO.Path]::GetPathRoot($root)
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

$previousEnvironment = @{}
foreach ($name in 'CARGO_TARGET_DIR', 'CARGO_NET_OFFLINE', 'GAME_ENGINE_ADMIN_BUNDLE_EXE',
    'TEMP', 'TMP', 'npm_config_cache', 'NODE_COMPILE_CACHE', 'CI')
{
    $previousEnvironment[$name] = [Environment]::GetEnvironmentVariable($name)
}

$workspace = $null
Push-Location -LiteralPath $root
try
{
    $workspace = New-ReleaseWorkspace $root
    $scratch = $workspace.Path
    $resourceStaging = Join-Path $scratch 'resources'
    if (!$cargoTarget) { $cargoTarget = Join-Path $scratch 'cargo' }
    $env:CARGO_TARGET_DIR = $cargoTarget
    if ($Offline) { $env:CARGO_NET_OFFLINE = 'true' }
    $env:TEMP = [IO.Directory]::CreateDirectory((Join-Path $scratch 'tmp')).FullName
    $env:TMP = $env:TEMP
    $env:npm_config_cache = Join-Path $scratch 'npm-cache'
    $env:NODE_COMPILE_CACHE = Join-Path $scratch 'node-cache'
    $env:CI = 'true' # Disable Angular's local disk cache for release builds.

    if ($UpdateCertificateThumbprint)
    {
        $certificate = Get-EngineReleaseCertificate $UpdateCertificateThumbprint
        $updateKey = [Security.Cryptography.X509Certificates.RSACertificateExtensions]::GetRSAPrivateKey($certificate)
        if (!$updateKey -or $updateKey.KeySize -lt 2048) { throw 'Use an RSA update certificate with at least 2048 bits.' }
    }
    $cargoArguments = @('build', '--locked', '--release', '--target', $targetTriple, '-p', 'game', '-p', 'compiler', '-p', 'authoring-agent-worker')
    if ($IncludeDemoProject)
    {
        $cargoArguments += @('--features', 'game/native-examples,compiler/native-examples')
    }
    Invoke-Checked 'cargo' $cargoArguments
    $buildDirectory = Join-Path $cargoTarget "$targetTriple\release"
    $player = Join-Path $buildDirectory 'game.exe'
    $worker = Join-Path $buildDirectory 'authoring-agent-worker.exe'
    if ($signer)
    {
        # Preserve Cargo's cache, including hard-linked build products.
        $player = (Copy-Item -LiteralPath $player -Destination $scratch -PassThru).FullName
        $worker = (Copy-Item -LiteralPath $worker -Destination $scratch -PassThru).FullName
        Set-EngineFileSignature $player $signer
        Set-EngineFileSignature $worker $signer
    }
    $agentFiles = [ordered]@{
        'authoring-agent-worker.exe' = $worker
        'bundle.json' = Join-Path $root 'crates/authoring-agent/profiles/game-development-support.json'
    }
    foreach ($relative in $engineHelpFiles.Keys)
    {
        $agentFiles[$relative] = $engineHelpFiles[$relative]
    }

    if ($IncludeDemoProject)
    {
        $sampleManifest = Join-Path $root 'projects\cinder-oath\project.json'
        $sampleStaging = Join-Path $scratch 'sample-staging'
        [IO.Directory]::CreateDirectory($sampleStaging) | Out-Null
        Invoke-Checked (Join-Path $buildDirectory 'compiler.exe') @('--stage', $sampleManifest, $sampleStaging)
        $sampleTitle = (Get-Content -Raw -LiteralPath $sampleManifest | ConvertFrom-Json).name
        $sample = Join-Path $sampleStaging $sampleTitle
    }

    $frontendOutput = Join-Path $scratch 'frontend'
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
    # The same SDK files accompany the installer, portable build and signed update feed.
    $gameplayFiles = [ordered]@{
        'SDK.md' = Join-Path $root 'docs/game-app-developer/index.md'
        'templates/blank.rs' = Join-Path $root 'examples/project-gameplay/templates/blank.rs'
        'templates/counter.rs' = Join-Path $root 'examples/project-gameplay/templates/counter.rs'
    }
    foreach ($relative in $gameplayFiles.Keys)
    {
        $source = Get-Item -LiteralPath $gameplayFiles[$relative]
        if ($source.PSIsContainer -or !$source.Length -or ($source.Attributes -band [IO.FileAttributes]::ReparsePoint))
        {
            throw "Missing or invalid project gameplay resource: $relative"
        }
        Add-TauriResource $resources $source.FullName "release/gameplay/$relative" $resourceStaging $repositoryDrive
    }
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
    $launcherOptions = @{
        Version = $editorConfig.version; Profile = $channelProfile; Notes = $ReleaseNotes
        Channel = $UpdateChannel; Key = $updateKey; TemplateDirectory = $TemplateDirectory
        AssetPackDirectory = $AssetPackDirectory
    }
    $portableResources = $resources.Clone()
    if (!$PortableOnly)
    {
        # Tauri prepares resources before building the NSIS-specific editor image.
        $null = New-EngineLauncher -Output $scratch -Resources $resources @launcherOptions
        $launcher = Join-Path $scratch 'game-engine-launcher.exe'
        if ($signer) { Set-EngineFileSignature $launcher $signer }
        Add-TauriResource $resources $launcher 'game-engine-launcher.exe' $resourceStaging $repositoryDrive
    }
    $overlay = Join-Path $scratch 'tauri-release.json'
    $config = @{
        mainBinaryName = $editorName
        version = $editorConfig.version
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
        $dashboardFrontend = Join-Path $scratch 'dashboard-frontend'
        $dashboardOverlay = Join-Path $scratch 'tauri-dashboard-release.json'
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
        if ($signer)
        {
            $dashboardExe = (Copy-Item -LiteralPath $dashboardExe -Destination $scratch -PassThru).FullName
            Set-EngineFileSignature $dashboardExe $signer
        }
        $env:GAME_ENGINE_ADMIN_BUNDLE_EXE = $dashboardExe
        $config.bundle.windows = @{
            nsis = @{ installerHooks = (Join-Path $PSScriptRoot 'installer-hooks.nsh').Replace('\', '/') }
        }
        $bundleArguments += @('--bundles', 'nsis')
    }
    if ($signer)
    {
        if (!$config.bundle.windows) { $config.bundle.windows = @{} }
        $config.bundle.windows.certificateThumbprint = $signer.Thumbprint
        $config.bundle.windows.digestAlgorithm = 'sha256'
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
    if (!$PortableOnly) { Assert-CopiedFile $launcher (Join-Path $buildDirectory 'game-engine-launcher.exe') }
    Assert-CopiedFile $player (Join-Path $builtResources 'player\game.exe')
    foreach ($relative in $gameplayFiles.Keys)
    {
        Assert-CopiedFile $gameplayFiles[$relative] (Join-Path $builtResources "gameplay/$relative")
    }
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

    New-Item -Path $output -ItemType Directory -ErrorAction Stop | Out-Null
    $portable = Join-Path $output 'Editor'
    $portablePlayer = Join-Path $portable 'release/player'
    [IO.Directory]::CreateDirectory($portablePlayer) | Out-Null
    Copy-Item -LiteralPath $editorExe -Destination $portable
    $portableEditor = Join-Path $portable "$editorName.exe"
    if ($signer)
    {
        $signature = Get-AuthenticodeSignature -LiteralPath $portableEditor
        if ($signature.Status -eq 'NotSigned') { Set-EngineFileSignature $portableEditor $signer }
        elseif ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $signer.Thumbprint)
        {
            throw 'Editor Authenticode verification failed.'
        }
    }
    # Bind the portable launcher and signed feed to the exact, final editor bytes.
    $portableResources[$portableEditor] = 'game-engine-editor.exe'
    $portableStage = Join-Path $scratch 'portable-launcher'
    [IO.Directory]::CreateDirectory($portableStage) | Out-Null
    $manifest = New-EngineLauncher -Output $portableStage -Resources $portableResources @launcherOptions
    $portableLauncher = Join-Path $portableStage 'game-engine-launcher.exe'
    if ($signer) { Set-EngineFileSignature $portableLauncher $signer }
    Copy-Item -LiteralPath $portableLauncher -Destination $portable
    Copy-Item -LiteralPath $player -Destination $portablePlayer
    foreach ($relative in $gameplayFiles.Keys)
    {
        $destination = Join-Path $portable "release/gameplay/$relative"
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($destination)) | Out-Null
        Copy-Item -LiteralPath $gameplayFiles[$relative] -Destination $destination
        Assert-CopiedFile $gameplayFiles[$relative] $destination
    }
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
    Write-Output "Windows Launcher: $(Join-Path $portable 'game-engine-launcher.exe')"
    if ($updateKey) { New-EngineUpdateFeed $portable $output $manifest $updateKey $TemplateDirectory $AssetPackDirectory }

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
        if ($signer)
        {
            $signature = Get-AuthenticodeSignature -LiteralPath $installer
            if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $signer.Thumbprint)
            {
                throw 'Installer Authenticode verification failed.'
            }
        }
        Write-Output "Windows Editor installer: $installer"
    }
}
finally
{
    Pop-Location
    if ($updateKey) { $updateKey.Dispose() }
    foreach ($name in $previousEnvironment.Keys)
    {
        if ($null -eq $previousEnvironment[$name])
        {
            Remove-Item -LiteralPath "Env:\$name" -ErrorAction SilentlyContinue
        }
        else { [Environment]::SetEnvironmentVariable($name, $previousEnvironment[$name]) }
    }
    if ($workspace)
    {
        try { Remove-ReleaseWorkspace $root $workspace }
        catch { Write-Warning "Release cleanup deferred: $_" -WarningAction Continue }
    }
}
