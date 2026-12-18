# The feature cleanup hook can reclaim an interrupted run after the lock closes.
function Assert-ReleaseDirectory([string]$Path)
{
    $directory = [IO.DirectoryInfo]::new($Path)
    while ($directory)
    {
        if (!$directory.Exists -or ($directory.Attributes -band [IO.FileAttributes]::ReparsePoint))
        {
            throw "Missing or redirected release directory: $($directory.FullName)"
        }
        $directory = $directory.Parent
    }
}

function New-ReleaseWorkspace([string]$Repository)
{
    $parent = $Repository
    Assert-ReleaseDirectory $parent
    foreach ($name in 'target', 'feature-work')
    {
        $parent = Join-Path $parent $name
        [IO.Directory]::CreateDirectory($parent) | Out-Null
        Assert-ReleaseDirectory $parent
    }

    $token = [Guid]::NewGuid().ToString('N').Substring(0, 16)
    $path = Join-Path $parent $token
    $lock = [IO.File]::Open("$path.lock", [IO.FileMode]::CreateNew, [IO.FileAccess]::ReadWrite, [IO.FileShare]::None)
    try
    {
        New-Item -ItemType Directory -Path $path -ErrorAction Stop | Out-Null
        Assert-ReleaseDirectory $path
        $marker = [Text.Encoding]::ASCII.GetBytes("game-engine-feature-v1 $token")
        $lock.Write($marker, 0, $marker.Length)
        $lock.Flush()
        return [pscustomobject]@{ Token = $token; Path = $path; Lock = $lock }
    }
    catch
    {
        $lock.Dispose()
        throw
    }
}

function Remove-ReleaseWorkspace([string]$Repository, $Workspace)
{
    $removed = $false
    try
    {
        $path = Join-Path $Repository "target\feature-work\$($Workspace.Token)"
        if ($Workspace.Token -cnotmatch '\A[0-9a-f]{16}\z' -or $Workspace.Path -cne $path -or
            $Workspace.Lock.Name -cne "$path.lock" -or (Resolve-Path -LiteralPath $path).Path -cne $path)
        {
            throw 'Unexpected release workspace path.'
        }
        Assert-ReleaseDirectory $path
        $link = Get-ChildItem -LiteralPath $path -Force -Recurse -Attributes ReparsePoint -ErrorAction Stop |
            Select-Object -First 1
        if ($link) { throw "Refusing to remove a linked workspace entry: $($link.FullName)" }
        Assert-ReleaseDirectory $path
        Remove-Item -LiteralPath $path -Force -Recurse -ErrorAction Stop
        if (Test-Path -LiteralPath $path) { throw "Release workspace still exists: $path" }
        $removed = $true
    }
    finally
    {
        $Workspace.Lock.Dispose()
        if ($removed)
        {
            Assert-ReleaseDirectory ([IO.Path]::GetDirectoryName($path))
            [IO.File]::Delete("$path.lock")
        }
    }
}
