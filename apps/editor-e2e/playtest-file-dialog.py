"""Select generated routes or models only in a disposable Editor's file dialog."""

import ctypes as c
from ctypes import wintypes as w
import atexit
import json
import os
from pathlib import Path
import sys
import time


pid = int(sys.argv[1])
image = Path(sys.argv[2]).resolve(strict=True)
title = sys.argv[3]
root = Path(sys.argv[4]).resolve(strict=True)
batch_title = 'Choose static GLB pack files'
suffixes = {
    'Export Playtest': '.json',
    'Replay Playtest': '.json',
    'Select Baseline Playtest': '.json',
    'Select Revised Playtest': '.json',
    'Import binary glTF model': '.glb',
    batch_title: '.glb',
}
if title not in suffixes:
    raise ValueError('Use a supported test file dialog title')
supplied = [Path(argument) for argument in sys.argv[5:]]
if not supplied or (title != batch_title and len(supplied) != 1) or len(supplied) > 16:
    raise ValueError('Use one fixture path or a bounded list for the GLB pack picker')
paths = []
for selected in supplied:
    if title == batch_title and not selected.is_absolute():
        raise ValueError('Use absolute GLB fixture paths')
    path = selected.parent.resolve(strict=True) / selected.name
    if not path.is_relative_to(root) or path.suffix != suffixes[title] or path.is_symlink():
        raise ValueError('Select a generated file of the required extension inside the case folder')
    if (title == 'Export Playtest' and path.exists()) or (title != 'Export Playtest' and not path.is_file()):
        raise ValueError('Open an existing fixture or export to a new path')
    paths.append(path)
if title == batch_title and (len(set(paths)) != len(paths) or len({path.parent for path in paths}) != 1):
    raise ValueError('Select distinct GLB fixtures from one disposable folder')
filename = ' '.join(f'"{path}"' for path in paths) if title == batch_title else str(paths[0])
if pid <= 0 or image.name.lower() != 'game-engine-editor.exe':
    raise ValueError('Use the disposable packaged Editor process')

kernel = c.WinDLL('kernel32', use_last_error=True)
kernel.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
kernel.OpenProcess.restype = w.HANDLE
kernel.QueryFullProcessImageNameW.argtypes = [w.HANDLE, w.DWORD, w.LPWSTR, c.POINTER(w.DWORD)]
kernel.CloseHandle.argtypes = [w.HANDLE]
kernel.WaitForSingleObject.argtypes = [w.HANDLE, w.DWORD]
process = kernel.OpenProcess(0x00101000, False, pid)  # SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
if not process:
    raise c.WinError(c.get_last_error())
atexit.register(kernel.CloseHandle, process)
name = c.create_unicode_buffer(32768)
length = w.DWORD(len(name))
if not kernel.QueryFullProcessImageNameW(process, 0, name, c.byref(length)):
    raise c.WinError(c.get_last_error())
if not os.path.samefile(name.value, image):
    raise RuntimeError('The expected Editor does not own this process')

user = c.WinDLL('user32', use_last_error=True)
visit = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [visit, w.LPARAM]
user.EnumChildWindows.argtypes = [w.HWND, visit, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowTextW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.GetClassNameW.argtypes = [w.HWND, w.LPWSTR, c.c_int]
user.IsWindowVisible.argtypes = [w.HWND]
user.IsWindowEnabled.argtypes = [w.HWND]
user.GetParent.argtypes = [w.HWND]
user.GetParent.restype = w.HWND
user.GetDlgItem.argtypes = [w.HWND, c.c_int]
user.GetDlgItem.restype = w.HWND
user.GetDlgCtrlID.argtypes = [w.HWND]
user.SendMessageTimeoutW.argtypes = [w.HWND, w.UINT, w.WPARAM, c.c_void_p, w.UINT, w.UINT, c.POINTER(w.WPARAM)]
user.SendMessageTimeoutW.restype = w.LPARAM
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]


def value(function, hwnd):
    result = c.create_unicode_buffer(260)
    function(hwnd, result, len(result))
    return result.value


def owns(hwnd):
    result = w.DWORD()
    user.GetWindowThreadProcessId(hwnd, c.byref(result))
    return result.value == pid and kernel.WaitForSingleObject(process, 0) == 0x102


def send(hwnd, message, wparam=0, lparam=None):
    if not owns(hwnd):
        raise RuntimeError('The scoped Editor window changed')
    result = w.WPARAM()
    if not user.SendMessageTimeoutW(hwnd, message, wparam, lparam, 0x0003, 600, c.byref(result)):
        raise RuntimeError(f'The scoped Editor window did not respond to message {message:#06x}')
    return result.value


def editor_windows():
    found = []

    @visit
    def see(hwnd, _):
        if owns(hwnd) and user.IsWindowVisible(hwnd):
            found.append((hwnd, value(user.GetClassNameW, hwnd), value(user.GetWindowTextW, hwnd)))
        return True

    user.EnumWindows(see, 0)
    return found


def filename_edit(hwnd):
    exact = []
    combos = []
    visible = []

    @visit
    def see(child, _):
        if not owns(child) or value(user.GetClassNameW, child) != 'Edit' or not user.IsWindowVisible(child):
            return True
        ancestry = []
        if user.GetDlgCtrlID(child) == 1152:  # Classic edit control edt1.
            exact.append(child)
        parent = user.GetParent(child)
        while parent and parent != hwnd:
            parent_id = user.GetDlgCtrlID(parent)
            parent_class = value(user.GetClassNameW, parent)
            ancestry.append((parent_class, parent_id))
            if parent_id == 1148:
                exact.append(child)
            if parent_class == 'ComboBoxEx32':
                combos.append(child)
            parent = user.GetParent(parent)
        visible.append((child, user.GetDlgCtrlID(child), ancestry))
        return True

    user.EnumChildWindows(hwnd, see, 0)
    found = list(set(exact or combos)) or [child for child, _, _ in visible]
    observed = [(edit_id, parents) for _, edit_id, parents in visible]
    return (found[0] if len(found) == 1 else None), observed


deadline = time.monotonic() + 9
observed_windows = set()
observed_controls = set()
default_title = 'Save As' if title == 'Export Playtest' else 'Open'
while time.monotonic() < deadline:
    windows = editor_windows()
    observed_windows.update((kind, caption) for _, kind, caption in windows)
    candidates = [(hwnd, caption) for hwnd, kind, caption in windows if kind == '#32770']
    matches = [hwnd for hwnd, caption in candidates if caption == title]
    if not matches and title != batch_title:
        matches = [hwnd for hwnd, caption in candidates if caption == default_title]
    if len(matches) == 1:
        hwnd = matches[0]
        edit, edits = filename_edit(hwnd)
        button = user.GetDlgItem(hwnd, 1)
        observed_controls.add(f'filename editors {edits!r}, confirmation present {bool(button)}')
        if edit and button and owns(button):
            break
    time.sleep(.07)
else:
    raise RuntimeError(f'Could not find the scoped fixture file dialog {title!r}. '
                       f'Observed windows: {sorted(observed_windows)!r}. '
                       f'Dialog controls: {sorted(observed_controls)!r}.')

# Populate the filename with an edit operation so the Shell receives the change notification.
send(hwnd, 0x0028, edit, c.c_void_p(1))  # WM_NEXTDLGCTL
if title == batch_title:
    # The Shell's filename edit defaults to one MAX_PATH, even for multi-select.
    units = len(filename.encode('utf-16-le')) // 2
    if units > 32767:
        raise ValueError('The bounded GLB file list does not fit in the filename edit')
    if units > send(edit, 0x00d5):  # EM_GETLIMITTEXT
        send(edit, 0x00c5, units)  # EM_SETLIMITTEXT
send(edit, 0x00b1, 0, c.c_void_p(-1))  # EM_SETSEL, select all
text = c.create_unicode_buffer(filename)
send(edit, 0x00c2, 0, c.cast(text, c.c_void_p))  # EM_REPLACESEL
current = c.create_unicode_buffer(len(text) + 5)
send(edit, 0x000d, len(current), c.cast(current, c.c_void_p))  # WM_GETTEXT
if current.value != filename:
    raise RuntimeError(f'Fixture filename edit retained {len(current.value)} of {len(filename)} expected characters')

if not owns(hwnd) or not owns(button) or not user.IsWindowEnabled(button):
    raise RuntimeError('The scoped fixture dialog changed before confirmation')
if title == batch_title and value(user.GetWindowTextW, hwnd) != title:
    raise RuntimeError('The GLB pack file dialog title changed before confirmation')
if not user.PostMessageW(hwnd, 0x0111, 1, button):  # WM_COMMAND, IDOK / BN_CLICKED
    raise c.WinError(c.get_last_error())
while time.monotonic() < deadline:
    if not owns(hwnd) or not user.IsWindowVisible(hwnd):
        if title != 'Export Playtest' or paths[0].is_file():
            print(json.dumps({'pid': pid, 'title': title}))
            break
    time.sleep(.05)
else:
    raise RuntimeError('The scoped fixture dialog did not complete the requested file selection: ' + title)
