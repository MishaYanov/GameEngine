"""Exercise foreground ownership and retries without desktop access."""
from pathlib import Path
import sys
import unittest
from unittest.mock import Mock, patch

with patch.object(sys, 'path', [str(Path(__file__).resolve().parents[1] / 'apps/editor-e2e'), *sys.path]):
    from native_focus import acquire_foreground


class SimulatedClock:
    now = 0.0

    def monotonic(self):
        return self.now

    def sleep(self, seconds):
        self.now += seconds


class NativeFocusTests(unittest.TestCase):
    def setUp(self):
        self.clock = SimulatedClock()
        self.target = 101
        self.foreground = 202
        self.request = Mock(return_value=True)

    def acquire(self, *, valid=lambda window: True, busy=lambda: False, timeout=2):
        with patch('native_focus.time', self.clock):
            return acquire_foreground(
                self.target, valid=valid, current=lambda: self.foreground,
                request=self.request, busy=busy, timeout=timeout,
            )

    def test_already_foreground_needs_no_request(self):
        self.foreground = self.target
        self.assertTrue(self.acquire())
        self.request.assert_not_called()
        self.assertEqual(self.clock.now, 0)

    def test_retries_after_thirty_seconds_until_permission_is_granted(self):
        def grant_later(window):
            if self.clock.now < 32:
                return False
            self.foreground = window
            return True

        self.request.side_effect = grant_later
        self.assertTrue(self.acquire(timeout=45))
        self.assertGreaterEqual(self.clock.now, 32)
        self.assertEqual(self.foreground, self.target)

    def test_accepted_request_does_not_prove_foreground_ownership(self):
        self.assertFalse(self.acquire())
        self.request.assert_called_with(self.target)
        self.assertGreaterEqual(self.clock.now, 2)

    def test_invalidated_window_never_receives_another_request(self):
        with self.assertRaises(RuntimeError):
            self.acquire(valid=lambda window: not self.request.called)
        self.request.assert_called_once_with(self.target)

    def test_active_menu_or_capture_suppresses_requests(self):
        self.assertFalse(self.acquire(busy=lambda: True))
        self.request.assert_not_called()


if __name__ == '__main__':
    unittest.main()
