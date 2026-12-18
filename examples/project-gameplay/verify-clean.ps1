# Windows PowerShell 5.1 or newer. Run from an extracted qualification kit on a Windows Vulkan host.
# The optional switch permits a development host and reports this weaker result explicitly.
[CmdletBinding()]
param([switch]$IsolatedPath)

$ErrorActionPreference = 'Stop'
$tools = @(Get-Command rustc.exe,cargo.exe,rustup.exe,compiler.exe,game-engine-editor.exe,engine-headless.exe -ErrorAction SilentlyContinue)
if (!$IsolatedPath -and ($tools.Count -or (Test-Path -LiteralPath "$env:USERPROFILE\.rustup\toolchains"))) {
    throw 'Development tools found. Use a clean Windows host or explicitly select -IsolatedPath for a local rehearsal.'
}
$checks = Get-Content -Raw -LiteralPath (Join-Path $PSScriptRoot 'checks.json') | ConvertFrom-Json
if ($checks.games.Count -ne 2 -or $checks.games[0].wasm -eq $checks.games[1].wasm) {
    throw 'Expected two different modules.'
}
$profilePath = Join-Path $PSScriptRoot ('qa-' + [Guid]::NewGuid().ToString('N'))
$profileRoot = [IO.Directory]::CreateDirectory($profilePath).FullName

function Get-QualificationDigest([string]$Path) {
    $algorithm = [System.Security.Cryptography.SHA256]::Create()
    $stream = [IO.File]::OpenRead($Path)
    try {
        return [BitConverter]::ToString($algorithm.ComputeHash($stream)).Replace('-', '')
    } finally {
        $stream.Dispose()
        $algorithm.Dispose()
    }
}

function Invoke-PlayerCheck {
    param($Game, [string]$Trace, [string[]]$Titles, [switch]$EnableSave)
    $path = Join-Path $PSScriptRoot $Game.name
    $exe = Join-Path $path 'game.exe'
    if ((Get-QualificationDigest $exe) -ne $checks.player) { throw "Unexpected Player in $path" }
    if ((Get-QualificationDigest (Join-Path $path 'assets/gameplay/main.wasm')) -ne $Game.wasm) {
        throw "Unexpected gameplay in $path"
    }
    if (Get-ChildItem -LiteralPath $path -File -Recurse | Where-Object {
        $_.Extension -in '.rs','.toml','.rlib' -or ($_.Extension -eq '.exe' -and $_.FullName -ne $exe)
    }) { throw "Found developer files in $path" }

    $start = [Diagnostics.ProcessStartInfo]::new()
    $start.FileName = $exe
    $start.Arguments = '--replay-playtest "' + (Join-Path $PSScriptRoot $Trace) + '"'
    if ($EnableSave) { $start.Arguments += ' --playtest-checkpoints' }
    $start.WorkingDirectory = $profileRoot
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.EnvironmentVariables.Clear()
    $start.EnvironmentVariables['SystemRoot'] = $env:SystemRoot
    $start.EnvironmentVariables['PATH'] = Join-Path $env:SystemRoot 'System32'
    foreach ($key in 'LOCALAPPDATA','APPDATA','USERPROFILE','TMP','TEMP','ENGINE_LOG_DIR') {
        $start.EnvironmentVariables[$key] = $profileRoot
    }
    $process = [Diagnostics.Process]::Start($start)
    try {
        $deadline = [datetime]::UtcNow.AddSeconds(90)
        $index = 0
        $last = ''
        while (!$process.HasExited) {
            if ([datetime]::UtcNow -gt $deadline) { throw "Replay timed out for $Trace" }
            $process.Refresh()
            $current = $process.MainWindowTitle
            if ($current -and $current -ne $last) {
                $last = $current
                if ($index -lt $Titles.Count -and $current -ceq $Titles[$index]) {
                    $index++
                    Write-Output "$($process.Id) $current"
                }
            }
            Start-Sleep -Milliseconds 12
        }
        $process.WaitForExit()
        if ($process.ExitCode -ne 0 -or $index -ne $Titles.Count) {
            throw "Unexpected result for $Trace. Exit $($process.ExitCode), matched $index/$($Titles.Count), last title '$last'."
        }
    } finally {
        if (!$process.HasExited) { $process.Kill(); $process.WaitForExit() }
        $process.Dispose()
    }
}

try {
    foreach ($game in $checks.games) {
        if ($game.name -notmatch '^[a-zA-Z0-9 _-]+$' -or $game.id -notmatch '^[a-z]+$') { throw 'Invalid fixture name' }
        Invoke-PlayerCheck $game ($game.id + '.json') $game.titles -EnableSave:$game.save
        if ($game.save) {
            $slots = @(Get-ChildItem -LiteralPath (Join-Path $profileRoot 'GameEngine\PlaytestCheckpoints') -Recurse -File -Filter '*.json')
            if ($slots.Count -ne 1) { throw 'Expected one replay checkpoint.' }
            $before = Get-QualificationDigest $slots[0].FullName
            Invoke-PlayerCheck $game ($game.id + '-resume.json') @($game.titles[-1]) -EnableSave
            if ((Get-QualificationDigest $slots[0].FullName) -ne $before) { throw 'Resume changed the checkpoint.' }
            Invoke-PlayerCheck $game ($game.id + '.json') $game.titles
            if ((Test-Path -LiteralPath (Join-Path $profileRoot 'GameEngine\Gameplay')) -or
                (Get-QualificationDigest $slots[0].FullName) -ne $before) { throw 'Replay isolation failed.' }
        }
    }
    if ($IsolatedPath) { 'PASS - development host, isolated Player environment' }
    else { 'PASS - clean-host check, no development tools detected' }
} finally {
    $item = Get-Item -LiteralPath $profileRoot
    if ($item.Parent.FullName -ne [IO.Path]::GetFullPath($PSScriptRoot) -or $item.Name -notmatch '^qa-[0-9a-f]{32}$' -or
        ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)) { throw 'Unexpected test profile location.' }
    Remove-Item -LiteralPath $profileRoot -Recurse -Force
}
