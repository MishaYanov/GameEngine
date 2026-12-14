# Shared by the Windows release builder and its isolated signing tests.
function Get-EngineReleaseVersion
{
    param([string]$Root, [string]$Base, [string]$Requested, [switch]$Auto)
    if ($Auto -and $Requested) { throw 'Specify either ReleaseVersion or AutoVersion.' }
    if ($Auto)
    {
        $count = git -C $Root rev-list --count HEAD
        if ($LASTEXITCODE -ne 0 -or $count -notmatch '^\d+$') { throw 'AutoVersion needs a Git checkout.' }
        $baseline = [version]$Base
        $Requested = '{0}.{1}.{2}' -f $baseline.Major, $baseline.Minor, ($baseline.Build + [int]$count)
    }
    if (!$Requested) { $Requested = $Base }
    if ($Requested -cnotmatch '\A(0|[1-9]\d{0,4})(\.(0|[1-9]\d{0,4})){2}\z' -or
        ($Requested.Split('.') | Where-Object { [int]$_ -gt 65535 }))
    {
        throw 'Expected a numeric major.minor.patch version with components below 65536.'
    }
    return $Requested
}

function Get-EngineReleaseCertificate
{
    param([string]$Thumbprint)
    if ($Thumbprint -notmatch '\A[0-9a-fA-F]{40}\z') { throw 'Expected a Windows certificate thumbprint.' }
    $certificate = Get-Item -LiteralPath "Cert:\CurrentUser\My\$Thumbprint" -ErrorAction Stop
    if (!$certificate.HasPrivateKey -or $certificate.NotAfter -le (Get-Date) -or $certificate.NotBefore -gt (Get-Date))
    {
        throw 'The requested certificate must be current and have a private key.'
    }
    return $certificate
}

function Set-EngineFileSignature
{
    param([string]$File, $Certificate)
    $signature = Set-AuthenticodeSignature -LiteralPath $File -Certificate $Certificate -HashAlgorithm SHA256
    if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -ne $Certificate.Thumbprint)
    {
        throw "Authenticode verification failed for $File"
    }
}

function New-EngineFileEntry
{
    param([string]$File, [string]$RelativePath)
    $item = Get-Item -LiteralPath $File -ErrorAction Stop
    if ($item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $item.Length -gt 512MB)
    {
        throw "Expected a regular release file under 512 MiB at $File"
    }
    return [ordered]@{ path = $RelativePath.Replace('\','/'); hash = (Get-FileHash -LiteralPath $File -Algorithm SHA256).Hash; size = $item.Length }
}

function New-EngineLauncher
{
    param(
        [string]$Output, [string]$Version, [string]$Profile, [string]$Notes, [hashtable]$Resources,
        [string]$Channel, [Security.Cryptography.RSA]$Key, [string]$TemplateDirectory, [string]$AssetPackDirectory
    )
    if (([bool]$Channel -ne [bool]$Key) -or (($TemplateDirectory -or $AssetPackDirectory) -and !$Key))
    {
        throw 'Supply both an update channel and its signing key.'
    }
    if ($Key -and $Key.KeySize -lt 2048) { throw 'Use an RSA update key with at least 2048 bits.' }
    if ($Notes.Length -gt 8192) { throw 'Limit release notes to 8192 characters.' }
    if ($Channel -and $Channel -notmatch '^[A-Za-z]:[\\/]')
    {
        $uri = [Uri]$Channel
        if (!$uri.IsAbsoluteUri -or $uri.Scheme -ne 'https' -or !$uri.Host -or $uri.UserInfo -or $uri.Query -or $uri.Fragment)
        {
            throw 'Use an HTTPS channel or an absolute local Windows directory.'
        }
    }
    $entries = @(
        foreach ($file in $Resources.Keys | Sort-Object)
        {
            $relative = $Resources[$file]
            if (Test-Path -LiteralPath $file -PathType Container)
            {
                $folder = (Get-Item -LiteralPath $file).FullName
                foreach ($child in Get-ChildItem -LiteralPath $folder -File -Recurse)
                {
                    New-EngineFileEntry $child.FullName ($relative + '/' + $child.FullName.Substring($folder.Length + 1))
                }
            }
            else { New-EngineFileEntry $file $relative }
        }
    )
    $templates = @(
        if ($TemplateDirectory)
        {
            foreach ($item in Get-ChildItem -LiteralPath $TemplateDirectory -File)
            {
                if ($item.Name -cnotmatch '\.(world|game)blueprint\.json$') { continue }
                if ($item.Length -gt 2MB) { throw "Oversized template $($item.Name)" }
                New-EngineFileEntry $item.FullName ('templates/' + $item.Name)
            }
        }
        if ($AssetPackDirectory)
        {
            foreach ($item in Get-ChildItem -LiteralPath $AssetPackDirectory -File)
            {
                if ($item.Name -cmatch '\.(png|glb|wav)$')
                {
                    New-EngineFileEntry $item.FullName ('assets/' + $item.Name)
                }
            }
        }
    )
    if ($entries.Count -ge 8192 -or $templates.Count -gt 256) { throw 'Too many release files.' }
    $manifest = [ordered]@{
        schema = 1; profile = $Profile; channel = $Channel; version = $Version; notes = $Notes
        files = $entries; templates = $templates
    }
    $config = [ordered]@{ baseline = $manifest }
    if ($Key)
    {
        $public = $Key.ExportParameters($false)
        $config.modulus = [Convert]::ToBase64String($public.Modulus)
        $config.exponent = [Convert]::ToBase64String($public.Exponent)
    }
    $settings = Join-Path $Output 'channel.json'
    [IO.File]::WriteAllText($settings, ($config | ConvertTo-Json -Compress -Depth 8), [Text.UTF8Encoding]::new($false))
    if ((Get-Item -LiteralPath $settings).Length -gt 4MB) { throw 'Launcher configuration exceeds the metadata limit.' }
    $compiler = Join-Path $env:WINDIR 'Microsoft.NET/Framework64/v4.0.30319/csc.exe'
    $icon = Join-Path $PSScriptRoot '../src-tauri/icons/icon.ico'
    $exe = Join-Path $Output 'game-engine-launcher.exe'
    $sources = @('Launcher.cs','Channel.cs','Installation.cs') | ForEach-Object { Join-Path $PSScriptRoot $_ }
    $arguments = @('/nologo','/target:winexe','/platform:x64','/optimize+','/warnaserror','/reference:System.Web.Extensions.dll',
        "/out:$exe", "/resource:$settings,channel.json", "/win32icon:$icon")
    & $compiler @arguments $sources | Out-Host
    if ($LASTEXITCODE -ne 0) { throw 'The Windows update launcher failed to compile.' }
    return $manifest
}

function New-EngineUpdateFeed
{
    # Produce artifacts only. A publisher copies objects first and latest.json last.
    param([string]$Portable, [string]$Output, $Manifest, [Security.Cryptography.RSA]$Key, [string]$TemplateDirectory, [string]$AssetPackDirectory)
    $feed = Join-Path $Output 'channel'
    $objects = Join-Path $feed 'objects'
    if (Test-Path -LiteralPath $feed) { throw 'Use an empty channel staging directory.' }
    [IO.Directory]::CreateDirectory($objects) | Out-Null
    if ($Manifest.files.path -cnotcontains 'game-engine-editor.exe') { throw 'Missing portable editor digest.' }
    $total = 0L
    foreach ($item in ($Manifest.files + $Manifest.templates))
    {
        $total += $item.size
        if ($total -gt 4GB -or $item.path.Length -gt 200) { throw 'Update exceeds path or size limits.' }
        $file = if ($item.path.StartsWith('templates/')) { Join-Path $TemplateDirectory ([IO.Path]::GetFileName($item.path)) }
                elseif ($item.path.StartsWith('assets/')) { Join-Path $AssetPackDirectory ([IO.Path]::GetFileName($item.path)) }
                else { Join-Path $Portable $item.path }
        $dest = Join-Path $objects $item.hash
        if (!(Test-Path -LiteralPath $dest)) { [IO.File]::Copy($file, $dest, $false) }
        if ((Get-FileHash -LiteralPath $dest).Hash -ne $item.hash) { throw "Release input changed at $file" }
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($Manifest | ConvertTo-Json -Depth 8 -Compress))
    $signature = $Key.SignData($bytes, [Security.Cryptography.HashAlgorithmName]::SHA256, [Security.Cryptography.RSASignaturePadding]::Pkcs1)
    $signed = [ordered]@{manifest = [Convert]::ToBase64String($bytes); signature = [Convert]::ToBase64String($signature)}
    $json = $signed | ConvertTo-Json -Compress
    if ($json.Length -gt 4MB) { throw 'Signed release exceeds the metadata limit.' }
    [IO.File]::WriteAllText((Join-Path $feed 'latest.json'), $json, [Text.UTF8Encoding]::new($false))
    Write-Output "Signed update channel staged in $feed"
}
