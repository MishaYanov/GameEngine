"""Bounded activation of one authenticated desktop test window. No input is sent here."""

import time


def acquire_foreground(window, *, valid, current, request, busy, timeout):
    deadline = time.monotonic() + timeout
    retry_at = 0
    interval = .25
    while True:
        if not valid(window):
            raise RuntimeError('The disposable foreground target changed or is no longer visible')
        if current() == window:
            return True
        now = time.monotonic()
        if now >= deadline:
            return False
        if now >= retry_at and not busy():
            # Activation can be asynchronous. Only the observed foreground HWND is proof.
            request(window)
            retry_at = now + interval
            interval = min(interval * 2, 2)
        time.sleep(min(.05, deadline - now))
