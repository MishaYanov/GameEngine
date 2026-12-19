param(
    [Parameter(Mandatory)][int]$EditorProcessId,
    [Parameter(Mandatory)][string]$EditorExecutable,
    [Parameter(Mandatory)][ValidateSet('manifest', 'destination', 'glb', 'export-host', 'runtime-file')][string]$Picker,
    [Parameter(Mandatory)][string]$FixtureRoot,
    [Parameter(Mandatory)][string]$Selection
)

$ErrorActionPreference = 'Stop'

$process = Get-Process -Id $EditorProcessId
$expectedImage = (Resolve-Path -LiteralPath $EditorExecutable).ProviderPath
if ((Split-Path $expectedImage -Leaf) -ne 'game-engine-editor.exe' -or
    !$process.Path -or (Resolve-Path -LiteralPath $process.Path).ProviderPath -ne $expectedImage) {
    throw 'Refusing to interact with a window outside the disposable Editor process.'
}

$root = (Resolve-Path -LiteralPath $FixtureRoot).ProviderPath.TrimEnd('\')
$target = (Resolve-Path -LiteralPath $Selection).ProviderPath
if (!$target.StartsWith($root + '\', [StringComparison]::OrdinalIgnoreCase)) {
    throw 'The picker selection must be inside the disposable fixture.'
}
$item = Get-Item -LiteralPath $target
if (($Picker -eq 'destination' -and !$item.PSIsContainer) -or
    ($Picker -eq 'manifest' -and ($item.PSIsContainer -or $item.Name -ne 'project.json')) -or
    ($Picker -eq 'glb' -and ($item.PSIsContainer -or $item.Extension -ne '.glb')) -or
    ($Picker -eq 'export-host' -and ($item.PSIsContainer -or $item.Extension -ne '.exe')) -or
    ($Picker -eq 'runtime-file' -and $item.PSIsContainer)) {
    throw 'The picker received a selection of the wrong kind.'
}
while ($item.FullName -ne $root) {
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) {
        throw 'The picker selection traverses a reparse point.'
    }
    $item = Get-Item -LiteralPath (Split-Path $item.FullName -Parent)
}

$title = switch ($Picker) {
    'manifest' { 'Open project.json' }
    'destination' { 'Choose a project destination folder' }
    'glb' { 'Import binary glTF model' }
    'export-host' { 'Choose a prebuilt project host' }
    'runtime-file' { 'Choose a project runtime file' }
}
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;

public static class EditorPickerWindows {
    private delegate bool VisitWindow(IntPtr window, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumWindows(VisitWindow visit, IntPtr data);
    [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr parent, VisitWindow visit, IntPtr data);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out int process);
    [DllImport("user32.dll")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] private static extern int GetDlgCtrlID(IntPtr window);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetClassName(IntPtr window, StringBuilder name, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)]
    private static extern int GetWindowText(IntPtr window, StringBuilder title, int length);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")]
    private static extern IntPtr SendText(IntPtr window, uint message, IntPtr length, string text,
        uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageTimeoutW")]
    private static extern IntPtr ReadText(IntPtr window, uint message, IntPtr length, StringBuilder text,
        uint flags, uint timeout, out IntPtr result);
    [DllImport("user32.dll")]
    private static extern bool PostMessage(IntPtr window, uint message, IntPtr command, IntPtr control);

    public static IntPtr[] Find(int expectedProcess, string expectedTitle, List<string> observed) {
        var matches = new List<IntPtr>();
        observed.Clear();
        EnumWindows((window, unused) => {
            int owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != expectedProcess || !IsWindowVisible(window)) return true;
            var title = new StringBuilder(256);
            var name = new StringBuilder(128);
            GetWindowText(window, title, title.Capacity);
            GetClassName(window, name, name.Capacity);
            observed.Add(name.ToString() + " " + title.ToString());
            if (name.ToString() == "#32770" && title.ToString() == expectedTitle) matches.Add(window);
            return true;
        }, IntPtr.Zero);
        return matches.ToArray();
    }

    public static IntPtr[] FindControl(IntPtr dialog, int expectedProcess, int expectedId, string expectedClass,
                                      List<string> observed) {
        var matches = new List<IntPtr>();
        EnumChildWindows(dialog, (window, unused) => {
            int owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != expectedProcess || !IsWindowVisible(window)) return true;
            var name = new StringBuilder(128);
            GetClassName(window, name, name.Capacity);
            int id = GetDlgCtrlID(window);
            if (name.ToString() == expectedClass) {
                var description = expectedClass + " " + id.ToString();
                if (!observed.Contains(description)) observed.Add(description);
                if (id == expectedId) matches.Add(window);
            }
            return true;
        }, IntPtr.Zero);
        return matches.ToArray();
    }

    public static void Select(IntPtr dialog, IntPtr field, IntPtr confirm, int expectedProcess, string path) {
        foreach (IntPtr window in new[] { dialog, field, confirm }) {
            int owner;
            GetWindowThreadProcessId(window, out owner);
            if (owner != expectedProcess) throw new InvalidOperationException("The test picker HWND was replaced.");
        }
        IntPtr result;
        const uint abortIfHung = 0x2;
        if (SendText(field, 0x000C, IntPtr.Zero, path, abortIfHung, 2000, out result) == IntPtr.Zero ||
            result == IntPtr.Zero) throw new InvalidOperationException("The picker filename field rejected the path.");
        var text = new StringBuilder(path.Length + 1);
        if (ReadText(field, 0x000D, (IntPtr)text.Capacity, text, abortIfHung, 2000, out result) == IntPtr.Zero ||
            text.ToString() != path) throw new InvalidOperationException("The picker did not retain the fixture path.");
        if (!PostMessage(confirm, 0x00F5, IntPtr.Zero, IntPtr.Zero))
            throw new InvalidOperationException("Could not submit the scoped test picker.");
    }
}
'@
$seen = [System.Collections.Generic.List[string]]::new()
$deadline = [DateTime]::UtcNow.AddSeconds(10)
do {
    $dialogs = @([EditorPickerWindows]::Find($EditorProcessId, $title, $seen))
    if ($dialogs.Count -eq 1) { break }
    if ($dialogs.Count -gt 1) { throw "More than one test dialog named '$title' is open." }
    Start-Sleep -Milliseconds 100
} while ([DateTime]::UtcNow -lt $deadline -and !$process.HasExited)

if ($dialogs.Count -ne 1) {
    throw "The disposable Editor did not open '$title'. Its visible windows were $($seen -join ', ')."
}
$dialog = $dialogs[0]
$fileNameId = if ($Picker -eq 'destination') { 1152 } else { 1148 }
$controls = [System.Collections.Generic.List[string]]::new()
$controlDeadline = [DateTime]::UtcNow.AddSeconds(3)
do {
    $fileName = @([EditorPickerWindows]::FindControl($dialog, $EditorProcessId, $fileNameId, 'Edit', $controls))
    $confirm = @([EditorPickerWindows]::FindControl($dialog, $EditorProcessId, 1, 'Button', $controls))
    if ($fileName.Count -eq 1 -and $confirm.Count -eq 1) { break }
    Start-Sleep -Milliseconds 100
} while ([DateTime]::UtcNow -lt $controlDeadline -and !$process.HasExited)

if ($fileName.Count -ne 1 -or $confirm.Count -ne 1 -or $process.HasExited) {
    throw "Expected filename and confirm controls in the test '$title' dialog. Controls: $($controls -join '; ')"
}
[EditorPickerWindows]::Select($dialog, $fileName[0], $confirm[0], $EditorProcessId, $target)
