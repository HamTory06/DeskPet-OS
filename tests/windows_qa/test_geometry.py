"""Check saved window measurements without creating a native window."""
import json
from pathlib import Path
import tempfile
import unittest

if __package__:
    from .report import geometry
else:
    from report import geometry


class GeometryTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.initial = dict(utc="2026-12-28T08:00:00Z", from_start=.5, client=[1280, 720],
                            display=[2560, 1440], dpi=96, monitors=1,
                            same_window=True, minimized=False, visible=True)
        self.changed = dict(self.initial, from_start=60, client=[800, 480])

    def trial(self, events, sizes, *, tracked=True, running=False, count=None):
        count = len(events) if count is None else count
        info = dict(requested_size="1280x720", client_size=[1280, 720], track_resizes=tracked,
                    status="running" if running else "passed", last_geometry=events[count - 1],
                    geometry_records=count)
        (self.folder / "geometry.jsonl").write_text(
            "".join(json.dumps(row) + "\n" for row in events), encoding="utf8")
        return geometry(self.folder, info, [dict(client_size=size) for size in sizes])

    def test_older_measurement_has_no_added_claims(self):
        self.assertIsNone(geometry(self.folder, {}, []))

    def test_fixed_window(self):
        report = self.trial([self.initial], [[1280, 720]] * 3, tracked=False)
        self.assertEqual(report["change_records"], 0)
        self.assertFalse(report["changed_size"])
        self.assertTrue(report["continuously_visible_at_observations"])

    def test_change_between_samples_and_return(self):
        third = dict(self.initial, from_start=80)
        result = self.trial([self.initial, self.changed, third], [[1280, 720]] * 2)
        self.assertEqual(result["change_records"], 2)
        self.assertTrue(result["changed_size"])
        self.assertEqual(result["last_client"], [1280, 720])

    def test_hidden_window_is_recorded_even_if_the_size_stays_the_same(self):
        hidden = dict(self.initial, from_start=65, visible=False, same_window=False)
        result = self.trial([self.initial, hidden], [[1280, 720]])
        self.assertFalse(result["continuously_visible_at_observations"])
        self.assertFalse(result["changed_size"])

    def test_fixed_sample_and_unlogged_change_are_rejected(self):
        with self.assertRaisesRegex(ValueError, "fixed-size"):
            self.trial([self.initial, self.changed], [[1280, 720], [800, 480]], tracked=False)
        with self.assertRaisesRegex(ValueError, "missing from geometry"):
            self.trial([self.initial], [[800, 480]])

    def test_only_running_trials_ignore_a_change_after_summary_publication(self):
        events = [self.initial, self.changed]
        result = self.trial(events, [[1280, 720]], running=True, count=1)
        self.assertEqual(result["change_records"], 0)
        with self.assertRaisesRegex(ValueError, "extra geometry"):
            self.trial(events, [[1280, 720]], count=1)

    def test_out_of_order_or_duplicate_change_is_invalid(self):
        with self.assertRaisesRegex(ValueError, "unordered"):
            self.trial([self.initial, dict(self.changed, from_start=.1)], [[1280, 720]])
        with self.assertRaisesRegex(ValueError, "duplicate"):
            self.trial([self.initial, dict(self.initial, from_start=12)], [[1280, 720]])


if __name__ == "__main__":
    unittest.main()
