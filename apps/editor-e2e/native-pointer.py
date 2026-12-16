"""Deliver bounded native input to a disposable Editor HWND."""

import atexit
import ctypes as C
import json
import os
import sys
import time
from ctypes import wintypes as W

from native_focus import acquire_foreground


def canonical_image(path):
    # The Editor export API supplies a Win32 verbatim path. The process image
    # lookup returns the equivalent non-verbatim spelling.
    path = os.path.normcase(os.path.realpath(path))
    prefix = chr(92) * 2 + '?' + chr(92)
    if path.startswith(prefix + 'unc' + chr(92)):
        return chr(92) * 2 + path[len(prefix) + 4:]
    return path.removeprefix(prefix)


PID = int(sys.argv[1])
EXPECTED_IMAGE = canonical_image(sys.argv[2])
ACTION = sys.argv[3]
PLAYER_ACTIONS = ('player-route-focus', 'player-route-down', 'player-route-up', 'player-route-close',
                  'player-route-pause', 'player-route-restart')
PLAYER = ACTION in PLAYER_ACTIONS
if PID <= 0 or os.path.basename(EXPECTED_IMAGE) != ('game.exe' if PLAYER else 'game-engine-editor.exe'):
    raise ValueError("Expected the disposable native test PID and executable")
ARGUMENTS = list(map(int, sys.argv[4:]))
user = C.WinDLL('user32', use_last_error=True)
kernel = C.WinDLL('kernel32', use_last_error=True)
callback_type = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
user.EnumWindows.argtypes = (callback_type, W.LPARAM)
user.EnumChildWindows.argtypes = (W.HWND, callback_type, W.LPARAM)
user.GetForegroundWindow.restype = W.HWND
user.GetWindowTextW.argtypes = (W.HWND, W.LPWSTR, C.c_int)
user.GetWindowThreadProcessId.argtypes = (W.HWND, C.POINTER(W.DWORD))
user.GetClientRect.argtypes = (W.HWND, C.POINTER(W.RECT))
user.GetDpiForWindow.argtypes = (W.HWND,)
user.PostMessageW.argtypes = (W.HWND, W.UINT, W.WPARAM, W.LPARAM)
kernel.OpenProcess.argtypes = (W.DWORD, W.BOOL, W.DWORD)
kernel.OpenProcess.restype = W.HANDLE
kernel.CloseHandle.argtypes = (W.HANDLE,)
kernel.WaitForSingleObject.argtypes = (W.HANDLE, W.DWORD)
kernel.WaitForSingleObject.restype = W.DWORD
kernel.QueryFullProcessImageNameW.argtypes = (W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD))

PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
SYNCHRONIZE = 0x00100000
WAIT_TIMEOUT = 0x102
process = kernel.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, False, PID)
if not process:
    raise C.WinError(C.get_last_error())
atexit.register(kernel.CloseHandle, process)

path = C.create_unicode_buffer(32768)
path_length = W.DWORD(len(path))
if not kernel.QueryFullProcessImageNameW(process, 0, path, C.byref(path_length)):
    raise C.WinError(C.get_last_error())
if canonical_image(path.value) != EXPECTED_IMAGE:
    raise RuntimeError('Refusing to deliver test input to a different process')


def belongs_to_test(hwnd):
    owner_pid = W.DWORD()
    user.GetWindowThreadProcessId(hwnd, C.byref(owner_pid))
    return owner_pid.value == PID and kernel.WaitForSingleObject(process, 0) == WAIT_TIMEOUT

def title(hwnd):
    value = C.create_unicode_buffer(256)
    user.GetWindowTextW(hwnd, value, len(value))
    return value.value

parents = []
children = []
@callback_type
def top(hwnd, _):
    if belongs_to_test(hwnd):
        parents.append(hwnd)
    return True

@callback_type
def descendant(hwnd, _):
    if belongs_to_test(hwnd) and title(hwnd) == 'Game Engine viewport':
        children.append(hwnd)
    return True

user.EnumWindows(top, 0)
if PLAYER:
    user.IsWindowVisible.argtypes = (W.HWND,)
    matches = [window for window in parents if user.IsWindowVisible(window) and title(window)]
else:
    for parent in parents:
        user.EnumChildWindows(parent, descendant, 0)
    matches = list(dict.fromkeys(children))
if len(matches) != 1:
    raise RuntimeError(f'Expected one native viewport in the test process, found {len(matches)}')
target = matches[0]
client = W.RECT()
if not user.GetClientRect(target, C.byref(client)):
    raise C.WinError(C.get_last_error())
width, height = client.right, client.bottom
dpi = user.GetDpiForWindow(target)
foreground_before = user.GetForegroundWindow()

def post(message, buttons, x, y):
    if not belongs_to_test(target) or title(target) != 'Game Engine viewport':
        raise RuntimeError('The target viewport changed during the gesture')
    if not (0 <= x < min(width, 32768) and 0 <= y < min(height, 32768)):
        raise ValueError('Test coordinates are outside the native client rectangle')
    if not user.PostMessageW(target, message, buttons, (y << 16) | x):
        raise C.WinError(C.get_last_error())
    time.sleep(0.12)

def settle_viewport_cursor(x, y):
    if not (0 <= x < width and 0 <= y < height and belongs_to_test(user.GetForegroundWindow())):
        raise RuntimeError('The test requires an in-bounds point in the foreground Editor')
    user.ClientToScreen.argtypes = (W.HWND, C.POINTER(W.POINT))
    user.WindowFromPoint.argtypes = (W.POINT,)
    user.WindowFromPoint.restype = W.HWND
    user.SetCursorPos.argtypes = (C.c_int, C.c_int)
    point = W.POINT(x, y)
    if (not user.ClientToScreen(target, C.byref(point)) or user.WindowFromPoint(point) != target
            or not belongs_to_test(user.GetForegroundWindow())):
        raise RuntimeError('The test point is covered or outside the disposable viewport')
    if not user.SetCursorPos(point.x, point.y):
        raise C.WinError(C.get_last_error())
    # Flush real movement before a posted button message; the viewport reads the last cursor event.
    time.sleep(.2)
    if not belongs_to_test(user.GetForegroundWindow()) or user.WindowFromPoint(point) != target:
        raise RuntimeError('The disposable viewport changed during the test gesture')

class MouseInput(C.Structure):
    _fields_ = [('dx', W.LONG), ('dy', W.LONG), ('mouseData', W.DWORD),
                ('dwFlags', W.DWORD), ('time', W.DWORD), ('dwExtraInfo', W.WPARAM)]

class KeyInput(C.Structure):
    _fields_ = [('wVk', W.WORD), ('wScan', W.WORD), ('dwFlags', W.DWORD),
                ('time', W.DWORD), ('dwExtraInfo', W.WPARAM)]

class InputData(C.Union):
    _fields_ = [('mouse', MouseInput), ('key', KeyInput)]

class Input(C.Structure):
    _fields_ = [('type', W.DWORD), ('data', InputData)]

user.SendInput.argtypes = (W.UINT, C.POINTER(Input), C.c_int)
user.SendInput.restype = W.UINT
class GuiThreadInfo(C.Structure):
    _fields_ = [('size', W.DWORD), ('flags', W.DWORD), ('active', W.HWND),
                ('focus', W.HWND), ('capture', W.HWND), ('menu_owner', W.HWND),
                ('moving', W.HWND), ('caret', W.HWND), ('caret_rect', W.RECT)]


class MenuBarInfo(C.Structure):
    _fields_ = [('size', W.DWORD), ('rect', W.RECT), ('menu', W.HMENU),
                ('submenu', W.HWND), ('flags', W.BOOL)]


user.GetAncestor.argtypes = (W.HWND, W.UINT)
user.GetAncestor.restype = W.HWND
user.SetForegroundWindow.argtypes = (W.HWND,)
user.SetForegroundWindow.restype = W.BOOL
user.GetGUIThreadInfo.argtypes = (W.DWORD, C.POINTER(GuiThreadInfo))
user.MapVirtualKeyW.argtypes = (W.UINT, W.UINT)
user.MapVirtualKeyW.restype = W.UINT
user.GetClassNameW.argtypes = (W.HWND, W.LPWSTR, C.c_int)
user.IsWindowVisible.argtypes = (W.HWND,)
user.GetMenuBarInfo.argtypes = (W.HWND, W.LONG, W.LONG, C.POINTER(MenuBarInfo))
user.GetMenuItemCount.argtypes = (W.HMENU,)
user.GetMenuStringW.argtypes = (W.HMENU, W.UINT, W.LPWSTR, C.c_int, W.UINT)
user.GetMenuState.argtypes = (W.HMENU, W.UINT, W.UINT)
user.GetMenuState.restype = W.UINT


def foreground_busy():
    info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
    if not user.GetGUIThreadInfo(0, C.byref(info)):
        return bool(user.GetForegroundWindow())
    return bool(info.capture or info.menu_owner or info.moving)


def request_foreground(window):
    # Only the no-input preflight can wait out a long Windows foreground lock.
    # Keep real case handoffs inside even the shortest native helper deadline.
    timeout = 240 if ACTION == 'foreground-probe' else 2
    return acquire_foreground(
        window, valid=lambda hwnd: belongs_to_test(hwnd) and user.IsWindowVisible(hwnd),
        current=user.GetForegroundWindow, request=user.SetForegroundWindow,
        busy=foreground_busy, timeout=timeout,
    )


def foreground_editor():
    parent = user.GetAncestor(target, 2)
    if not belongs_to_test(parent) or title(parent) != 'Game Engine':
        raise RuntimeError('Expected the disposable Editor main window')
    if (not request_foreground(parent) or not belongs_to_test(parent)
            or user.GetForegroundWindow() != parent):
        raise RuntimeError('Native popup testing requires the disposable Editor in the foreground')


def forward_route_key(pressed, reverse=False):
    if not belongs_to_test(target):
        raise RuntimeError('The native route target no longer belongs to the test')
    if pressed and not belongs_to_test(user.GetForegroundWindow()):
        raise RuntimeError('The native route test window must own foreground before sending movement')
    # W or S scan code and Win32 key transition flags. Delivery is restricted to the
    # verified HWND, so this does not touch another window's keyboard state.
    key, scan = (0x53, 0x1F) if reverse else (0x57, 0x11)
    flags = 1 | (scan << 16) | (0 if pressed else (3 << 30))
    message = 0x0100 if pressed else 0x0101
    if not user.PostMessageW(target, message, key, flags):
        raise C.WinError(C.get_last_error())


def hold_route_key(milliseconds, reverse):
    if not 50 <= milliseconds <= 1500 or reverse not in (0, 1):
        raise ValueError('Expected a bounded movement duration and a direction flag')
    info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
    if (not belongs_to_test(user.GetForegroundWindow()) or
            not user.GetGUIThreadInfo(0, C.byref(info)) or info.focus != target):
        raise RuntimeError('Physical route input requires the disposable Game viewport to own keyboard focus')
    virtual_key, scan = (0x53, 0x1F) if reverse else (0x57, 0x11)
    user.GetAsyncKeyState.argtypes = (C.c_int,)
    user.GetAsyncKeyState.restype = C.c_short
    if user.GetAsyncKeyState(virtual_key) < 0:
        raise RuntimeError('Release the movement key before starting the disposable route test')

    def send(released):
        input_flags = 0x0008 | (0x0002 if released else 0)
        event = Input(1, InputData(key=KeyInput(0, scan, input_flags, 0, 0)))
        if user.SendInput(1, C.byref(event), C.sizeof(event)) != 1:
            raise C.WinError(C.get_last_error())

    send(False)
    try:
        deadline = time.monotonic() + milliseconds / 1000
        while time.monotonic() < deadline:
            if (not belongs_to_test(user.GetForegroundWindow()) or
                    not user.GetGUIThreadInfo(0, C.byref(info)) or info.focus != target):
                raise RuntimeError('The disposable Game viewport lost keyboard focus during physical movement')
            time.sleep(.025)
    finally:
        send(True)


def transform_tool_key(key):
    scans = {0x45: 0x12, 0x52: 0x13}  # Scene shortcuts E and R.
    if key not in scans:
        raise ValueError('Expected the Rotate or Scale shortcut')
    info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
    if (not belongs_to_test(user.GetForegroundWindow()) or
            not user.GetGUIThreadInfo(0, C.byref(info)) or
            info.focus != target or not belongs_to_test(target)):
        raise RuntimeError('The disposable Scene viewport must retain keyboard focus')
    flags = 1 | (scans[key] << 16)
    for message, transition in ((0x0100, 0), (0x0101, 3 << 30)):
        if not user.PostMessageW(target, message, key, flags | transition):
            raise C.WinError(C.get_last_error())


def save_clip_from_viewport():
    foreground_editor()
    center = (width // 2, height // 2)
    post(0x0200, 0, *center)
    post(0x0201, 1, *center)
    post(0x0202, 0, *center)
    info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
    if (not belongs_to_test(user.GetForegroundWindow()) or not belongs_to_test(target) or
            not user.GetGUIThreadInfo(0, C.byref(info)) or info.focus != target):
        raise RuntimeError('The disposable Animation viewport must own focus for Ctrl+S')
    user.GetAsyncKeyState.argtypes = (C.c_int,)
    user.GetAsyncKeyState.restype = C.c_short
    if any(user.GetAsyncKeyState(key) < 0 for key in (0x11, 0x53)):
        raise RuntimeError('Release Control and S before starting the disposable save test')

    # Send one bounded chord so the Control state reaches Winit's modifiers event.
    chords = [(0x1D, False), (0x1F, False), (0x1F, True), (0x1D, True)]
    events = (Input * len(chords))(*[
        Input(1, InputData(key=KeyInput(0, scan, 0x0008 | (0x0002 if up else 0), 0, 0)))
        for scan, up in chords
    ])
    count = user.SendInput(len(events), events, C.sizeof(Input))
    if count != len(events):
        if count:
            releases = (Input * 2)(events[2], events[3])
            user.SendInput(len(releases), releases, C.sizeof(Input))
        raise C.WinError(C.get_last_error())


def visible_editor_menus():
    menus = []
    if not belongs_to_test(user.GetForegroundWindow()):
        return menus
    info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
    popup_menu_mode = 0x10
    if not user.GetGUIThreadInfo(0, C.byref(info)) or not info.flags & popup_menu_mode:
        return menus
    if not belongs_to_test(info.menu_owner):
        return menus
    for window in parents:
        name = C.create_unicode_buffer(64)
        user.GetClassNameW(window, name, len(name))
        if name.value != '#32768' or not user.IsWindowVisible(window) or not belongs_to_test(window):
            continue
        bar = MenuBarInfo(size=C.sizeof(MenuBarInfo))
        popup_object = -4
        if user.GetMenuBarInfo(window, popup_object, 0, C.byref(bar)) and bar.menu:
            menus.append((window, bar.menu))
    return menus


def send_menu_keys(keys):
    for code in keys:
        if not visible_editor_menus():
            raise RuntimeError('The disposable Editor no longer owns the foreground popup')
        info = GuiThreadInfo(size=C.sizeof(GuiThreadInfo))
        if not user.GetGUIThreadInfo(0, C.byref(info)) or not belongs_to_test(info.menu_owner):
            raise RuntimeError('The popup owner no longer belongs to the disposable Editor')
        # Feed the owned UI thread's menu loop without sending global keyboard input.
        scan = user.MapVirtualKeyW(code, 4)  # MAPVK_VK_TO_VSC_EX
        flags = 1 | ((scan & 0xFF) << 16) | ((scan > 0xFF) << 24)
        for message, transition in ((0x0100, 0), (0x0101, 3 << 30)):
            if not user.PostMessageW(info.menu_owner, message, code, flags | transition):
                raise C.WinError(C.get_last_error())
        time.sleep(.045)


def menu_select(label):
    by_position = 0x400
    disabled_flags = 0x3
    highlighted_flag = 0x80
    matching = []
    for _, menu in visible_editor_menus():
        for index in range(user.GetMenuItemCount(menu)):
            state = user.GetMenuState(menu, index, by_position)
            if state & disabled_flags:
                continue
            name = C.create_unicode_buffer(256)
            user.GetMenuStringW(menu, index, name, len(name), by_position)
            if name.value == label:
                matching.append((menu, index))
    if len(matching) != 1:
        raise RuntimeError(f'Expected one owned popup row with label {label!r}, found {len(matching)}')
    menu, index = matching[0]
    # Observe the actual Windows highlight instead of assuming which rows Down skips.
    for _ in range(user.GetMenuItemCount(menu) + 1):
        if user.GetMenuState(menu, index, by_position) & highlighted_flag:
            send_menu_keys([0x0D])
            return
        send_menu_keys([0x28])
    raise RuntimeError(f'Could not highlight owned popup row {label!r}')


# Device state is needed for the one-time sample when focus transfers to the child.
def hold_forward_and_shift(x, y):
    if not foreground_before or not belongs_to_test(foreground_before):
        raise RuntimeError('Physical flight test requires the disposable Editor in the foreground')

    user.GetAsyncKeyState.argtypes = (C.c_int,)
    user.GetAsyncKeyState.restype = C.c_short
    scans = (0x11, 0x2A)  # Physical W and left Shift.
    if any(user.GetAsyncKeyState(user.MapVirtualKeyW(scan, 3)) < 0 for scan in scans):
        raise RuntimeError('Release W and Shift before starting the disposable flight test')

    def send_key(scan, released):
        if not released and not belongs_to_test(user.GetForegroundWindow()):
            raise RuntimeError('The Editor lost foreground ownership before test input')
        key = Input(1, InputData(key=KeyInput(0, scan, 0x0008 | (0x0002 if released else 0), 0, 0)))
        if user.SendInput(1, C.byref(key), C.sizeof(key)) != 1:
            raise C.WinError(C.get_last_error())

    pressed = []
    try:
        post(0x0200, 0, x, y)
        for scan in scans:
            send_key(scan, False)
            pressed.append(scan)
        time.sleep(0.08)
        if not belongs_to_test(user.GetForegroundWindow()):
            raise RuntimeError('The Editor lost foreground ownership before flight capture')
        post(0x0204, 2, x, y)
        try:
            time.sleep(1.68)
            if not belongs_to_test(user.GetForegroundWindow()):
                raise RuntimeError('The Editor lost foreground ownership during flight')
        finally:
            post(0x0205, 0, x, y)
    finally:
        for scan in reversed(pressed):
            send_key(scan, True)


def inspect_region(points):
    # This only reads the clipping region for the checked test process.
    gdi = C.WinDLL('gdi32', use_last_error=True)
    gdi.CreateRectRgn.argtypes = (C.c_int, C.c_int, C.c_int, C.c_int)
    gdi.CreateRectRgn.restype = W.HANDLE
    gdi.PtInRegion.argtypes = (W.HANDLE, C.c_int, C.c_int)
    gdi.PtInRegion.restype = W.BOOL
    gdi.DeleteObject.argtypes = (W.HANDLE,)
    user.GetWindowRgn.argtypes = (W.HWND, W.HANDLE)
    region = gdi.CreateRectRgn(0, 0, 0, 0)
    if not region:
        raise C.WinError(C.get_last_error())
    try:
        clipped = user.GetWindowRgn(target, region) != 0
        return dict(clipped=clipped, points_visible=[
            bool(gdi.PtInRegion(region, x, y)) if clipped else 0 <= x < width and 0 <= y < height
            for x, y in points
        ])
    finally:
        gdi.DeleteObject(region)


menu_windows = []
clip = None
if ACTION in ('menu-focus', 'foreground-probe'):
    foreground_editor()
elif ACTION == 'player-route-focus':
    if not belongs_to_test(target):
        raise RuntimeError('The Player route window changed')
    if (not request_foreground(target) or not belongs_to_test(target)
            or user.GetForegroundWindow() != target):
        raise RuntimeError('The disposable Player must be in the foreground')
elif ACTION in ('player-route-pause', 'player-route-restart'):
    if ARGUMENTS or not belongs_to_test(target) or user.GetForegroundWindow() != target:
        raise RuntimeError('Player shortcuts require the foreground disposable Player')
    key, scan = (0x20, 0x39) if ACTION == 'player-route-pause' else (0x79, 0x44)
    if not user.PostMessageW(target, 0x0100, key, 1 | (scan << 16)):
        raise C.WinError(C.get_last_error())
    time.sleep(0.08)
    if not belongs_to_test(target) or not user.PostMessageW(target, 0x0101, key, 1 | (scan << 16) | (3 << 30)):
        raise RuntimeError('The disposable Player could not receive the key release')
elif ACTION in ('route-down', 'route-up', 'player-route-down', 'player-route-up'):
    if ARGUMENTS not in ([], [1]):
        raise ValueError('Expected the default forward direction or reverse flag 1')
    forward_route_key(ACTION.endswith('-down'), bool(ARGUMENTS))
elif ACTION == 'route-hold':
    if len(ARGUMENTS) != 2:
        raise ValueError('Expected a physical route duration and direction')
    hold_route_key(*ARGUMENTS)
elif ACTION == 'transform-tool':
    if len(ARGUMENTS) != 1:
        raise ValueError('Expected one Scene transform shortcut')
    transform_tool_key(ARGUMENTS[0])
elif ACTION == 'save-clip':
    if ARGUMENTS:
        raise ValueError('Ctrl+S takes no input arguments')
    save_clip_from_viewport()
elif ACTION == 'player-route-close':
    if not belongs_to_test(target):
        raise RuntimeError('The Player route window changed')
    if not user.PostMessageW(target, 0x0010, 0, 0):  # WM_CLOSE flushes the recording.
        raise C.WinError(C.get_last_error())
elif ACTION == 'region-info':
    if len(ARGUMENTS) != 4:
        raise ValueError('Expected an inside point and an outside point')
    clip = inspect_region((ARGUMENTS[:2], ARGUMENTS[2:]))
elif ACTION == 'menu-info':
    menu_windows = [menu_window for menu_window, _ in visible_editor_menus()]
elif ACTION == 'menu-open-create':
    menu_select('Create Object')
elif ACTION == 'menu-pick-cube':
    menu_select('Cube')
elif ACTION == 'menu-start-measurement':
    menu_select('Start Measurement')
elif ACTION == 'menu-measure-to-here':
    menu_select('Measure to Here')
elif ACTION == 'menu-clear-measurement':
    menu_select('Clear Measurement')
elif ACTION == 'menu-escape':
    send_menu_keys([0x1B])
elif ACTION == 'flight-held-keys':
    if len(ARGUMENTS) != 2:
        raise ValueError('Expected the client coordinates for flight capture')
    hold_forward_and_shift(*ARGUMENTS)
elif ACTION == 'left-release':
    if len(ARGUMENTS) != 2:
        raise ValueError('Expected two client coordinates for the unpaired release')
    post(0x0202, 0, *ARGUMENTS)
elif ACTION == 'capture-loss':
    if len(ARGUMENTS) != 2:
        raise ValueError('Expected two client coordinates for capture loss')
    post(0x0200, 0, *ARGUMENTS)
    post(0x0201, 1, *ARGUMENTS)
    try:
        if not belongs_to_test(target) or title(target) != 'Game Engine viewport':
            raise RuntimeError('The target viewport changed before capture loss')
        if not user.PostMessageW(target, 0x0215, 0, 0):  # WM_CAPTURECHANGED, no new owner.
            raise C.WinError(C.get_last_error())
        time.sleep(.15)
    finally:
        post(0x0202, 0, *ARGUMENTS)
elif ACTION in ('click', 'drag', 'right-click', 'right-drag', 'context-click', 'viewport-drag'):
    right = ACTION.startswith('right-') or ACTION == 'context-click'
    drag = ACTION.endswith('drag')
    expected = 4 if drag else 2
    if len(ARGUMENTS) != expected:
        raise ValueError(f'Expected {expected} client coordinates')
    x, y = ARGUMENTS[:2]
    end_x, end_y = ARGUMENTS[2:] if drag else (x, y)
    if not (0 <= end_x < min(width, 32768) and 0 <= end_y < min(height, 32768)):
        raise ValueError('Gesture would leave the native client rectangle')
    down_message, up_message, button = (0x0204, 0x0205, 2) if right else (0x0201, 0x0202, 1)
    if ACTION in ('context-click', 'viewport-drag'):
        settle_viewport_cursor(x, y)
    post(0x0200, 0, x, y)
    post(down_message, button, x, y)
    try:
        if drag:
            if ACTION == 'viewport-drag':
                settle_viewport_cursor(end_x, end_y)
            post(0x0200, button, end_x, end_y)
    finally:
        post(up_message, 0, end_x, end_y)
elif ACTION != 'info':
    raise ValueError('Unknown action')

foreground_after = user.GetForegroundWindow()
print(json.dumps(dict(pid=PID, hwnd=target, width=width, height=height, dpi=dpi,
    menus=menu_windows, clip=clip, viewport_visible=bool(user.IsWindowVisible(target)),
    foreground_unchanged=foreground_before == foreground_after)))
