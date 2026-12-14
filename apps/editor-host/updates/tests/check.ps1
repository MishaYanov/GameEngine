# Build and verify a local feed using only an ephemeral key and inert fixture files.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$OutputDirectory)

$ErrorActionPreference = 'Stop'
$source = (Get-Item -LiteralPath (Join-Path $PSScriptRoot '..')).FullName
. (Join-Path $source 'release.ps1')

$folder = Join-Path ([IO.Path]::GetFullPath($OutputDirectory)) ([Guid]::NewGuid().ToString('N'))
$portable = Join-Path $folder 'Editor'
$feed = Join-Path $folder 'channel'
$prepared = Join-Path $folder 'next'
$templates = Join-Path $folder 'templates'
foreach ($path in @($portable, $prepared, $templates))
{
    [IO.Directory]::CreateDirectory($path) | Out-Null
}

function Save-TestEnvelope
{
    param($Key, $Manifest, [string]$Name, [switch]$Corrupt)
    $bytes = [Text.Encoding]::UTF8.GetBytes(($Manifest | ConvertTo-Json -Depth 8 -Compress))
    $signature = $Key.SignData($bytes, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    if ($Corrupt) { $signature[1] = $signature[1] -bxor 1 }
    $signed = @{manifest = [Convert]::ToBase64String($bytes); signature = [Convert]::ToBase64String($signature)}
    [IO.File]::WriteAllText((Join-Path $folder $Name), ($signed | ConvertTo-Json -Compress))
}

function New-TestResources
{
    param([string]$Root, [string]$Player)
    $map = @{}
    foreach ($name in @('release/player/game.exe','release/agent/bundle.json','release/agent/authoring-agent-worker.exe'))
    {
        $path = Join-Path $Root $name
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path)) | Out-Null
        $contents = if ($name -eq 'release/player/game.exe') { $Player } else { $name }
        [IO.File]::WriteAllText($path, $contents)
        $map[$path] = $name
    }
    $editor = Join-Path $Root 'game-engine-editor.exe'
    [IO.File]::WriteAllText($editor, 'test editor')
    $map[$editor] = 'game-engine-editor.exe'
    return $map
}

$previousTemp = $env:TEMP
$previousTmp = $env:TMP
$key = [Security.Cryptography.RSA]::Create()
try
{
    $key.KeySize = 2048
    $env:TEMP = $folder
    $env:TMP = $folder
    $old = New-TestResources $portable 'Old player'
    $new = New-TestResources $prepared 'New player'
    [IO.File]::WriteAllText((Join-Path $templates 'Forest.worldblueprint.json'), '{}')
    [IO.File]::WriteAllText((Join-Path $templates 'Forest.glb'), 'tree')
    [IO.File]::WriteAllText((Join-Path $templates 'ignored.txt'), 'auxiliary file')
    $null = New-EngineLauncher $folder '1.1.0' 'standard-x64' 'Installed' $old $feed $key
    $options = @{
        Version = '1.1.1'; Profile = 'standard-x64'; Notes = 'New player'
        Channel = $feed; Key = $key; TemplateDirectory = $templates; AssetPackDirectory = $templates
    }
    $next = New-EngineLauncher -Output $prepared -Resources $new @options
    if ($next.templates.Count -ne 2) { throw 'Invalid template selection.' }
    $launcher = Join-Path $prepared 'game-engine-launcher.exe'
    $result = Start-Process -FilePath $launcher -ArgumentList '--verify' -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode) { throw 'The bundled resource check failed.' }
    New-EngineUpdateFeed $prepared $folder $next $key $templates $templates
    Save-TestEnvelope $key $next 'invalid.json' -Corrupt
    $next.profile = 'demo-x64'
    Save-TestEnvelope $key $next 'wrong.json'
    $next.profile = 'standard-x64'
    # Keep all required files present so path validation is the only reason to reject.
    $next.files += [ordered]@{path = 'release/CON .txt'; hash = $next.files[0].hash; size = $next.files[0].size}
    Save-TestEnvelope $key $next 'reserved.json'
    $next.files[-1].path = 'release/../other.txt'
    Save-TestEnvelope $key $next 'path.json'

    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $test = Join-Path $folder 'check.exe'
    $sources = @('Channel.cs','Installation.cs','tests/Check.cs') | ForEach-Object { Join-Path $source $_ }
    & $compiler /nologo /target:exe /platform:x64 /warnaserror /reference:System.Web.Extensions.dll "/out:$test" $sources
    if ($LASTEXITCODE -ne 0) { throw 'Test compilation failed.' }
    # A junction to a second inert test directory models a redirected cache or resource.
    $junction = Join-Path $folder 'redirected'
    $null = New-Item -ItemType Junction -Path $junction -Target $templates
    try
    {
        & $test $folder
        if ($LASTEXITCODE -ne 0) { throw 'Channel checks failed.' }
    }
    finally
    {
        if ((Get-Item -LiteralPath $junction).LinkType -eq 'Junction') { [IO.Directory]::Delete($junction) }
    }
    $root = (Get-Item -LiteralPath (Join-Path $source '../../..')).FullName
    $patch = git -C $root rev-list --count HEAD
    if ((Get-EngineReleaseVersion $root '1.0.0' -Auto) -ne "1.0.$patch") { throw 'AutoVersion failed.' }
    if ((Get-EngineReleaseVersion $root '1.0.0' '1.2.3') -ne '1.2.3') { throw 'Version override failed.' }
    foreach ($version in @('00.0.0', '1.2', '2.3.99999'))
    {
        try { $null = Get-EngineReleaseVersion $root '1.0.0' $version }
        catch { continue }
        throw 'Invalid version accepted.'
    }
    Write-Output 'Release version checks passed.'
    $image = Join-Path $prepared 'game-engine-editor.exe'
    [IO.File]::WriteAllText($image, 'tampered')
    $result = Start-Process -FilePath $launcher -ArgumentList '--verify' -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 1) { throw 'The launcher accepted a damaged editor.' }
    [IO.File]::WriteAllText($image, 'test editor')
    [IO.File]::WriteAllText((Join-Path $prepared 'release/player/game.exe'), 'tampered')
    $result = Start-Process -FilePath $launcher -ArgumentList '--verify' -WindowStyle Hidden -Wait -PassThru
    if ($result.ExitCode -ne 1) { throw 'The launcher accepted a damaged player.' }
    Write-Output 'Bundled resource integrity checks passed.'
}
finally
{
    $env:TEMP = $previousTemp
    $env:TMP = $previousTmp
    $key.Dispose()
}
