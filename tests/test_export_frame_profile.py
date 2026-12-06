"""Checks for shared native presentation profile export."""

import json
from pathlib import Path
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / 'scripts'))
from export_frame_profile import export_profile


def snapshot():
    return {
        'schema_version': 1, 'session_id': 'editor-25-1000', 'process_id': 25, 'device_id': 1,
        'updated_ms': 1700, 'inventory_available': True, 'inventory_truncated': False,
        'totals': {'allocation_bytes': 256, 'peak_allocation_bytes': 300},
        'resources': [{'kind': 'buffer', 'allocation_bytes': 256, 'released_ms': None},
                      {'kind': 'image', 'allocation_bytes': 44, 'released_ms': 1600}],
        'presentation': {'discarded_samples': 1, 'samples': [
            {'unix_ms': 1200, 'gap_us': 100000, 'queue_present_us': 20, 'gpu_time_ms': None},
            {'unix_ms': 1400, 'gap_us': 200000, 'queue_present_us': 25, 'gpu_time_ms': 3.5},
            {'unix_ms': 1700, 'gap_us': 300000, 'queue_present_us': 28, 'gpu_time_ms': 4.0},
        ]},
    }


class FrameProfileTests(unittest.TestCase):
    def test_window_skips_first_gap_and_reports_memory_from_the_snapshot(self):
        profile = export_profile(snapshot(), start=1250)
        self.assertEqual([frame['ts'] for frame in profile['traceEvents']], [0, 300000])
        metadata = profile['metadata']
        self.assertEqual(metadata['host_gaps_us'], {'samples': 1, 'median': 300000, 'p95': 300000, 'max': 300000})
        self.assertEqual(metadata['memory']['inventory_allocation_bytes_by_kind'], {'buffer': 256})
        self.assertEqual(metadata['discarded_samples'], 1)

    def test_joins_only_loads_for_the_same_session_and_preserves_phase_durations(self):
        log_entry = {'timestamp_ms': 1190, 'process_id': 25, 'session_id': 'editor-25-1000', 'component': 'scene_load',
                     'message': json.dumps({'schema_version': 1, 'request_id': '40d11a34-0161-40c4-b1da-9cba58098f04',
                                            'host': 'editor', 'scope': 'authored', 'outcome': 'presented',
                                            'elapsed_us': 100000, 'cpu_us': 20000, 'queue_us': 5000,
                                            'gpu_us': 70000, 'presentation_us': 5000, 'first_present_us': 100000})}
        with tempfile.TemporaryDirectory(dir=ROOT / 'target') as directory:
            log = Path(directory) / 'events.jsonl'
            log.write_text(json.dumps(log_entry) + '\n' + json.dumps({**log_entry, 'session_id': 'different'}) + '\n', encoding='utf-8')
            profile = export_profile(snapshot(), logs=[log])
        self.assertEqual(profile['metadata']['scene_loads'], 1)
        stages = [(event['ts'], event['dur']) for event in profile['traceEvents'] if event['ph'] == 'X']
        self.assertEqual(stages, [(0, 100000), (0, 20000), (20000, 5000), (25000, 70000), (95000, 5000)])

    def test_rejects_unordered_out_of_window_or_absent_captures(self):
        metrics = snapshot()
        with self.assertRaisesRegex(ValueError, 'No presentation samples'):
            export_profile(metrics, stop=1150)
        metrics['presentation']['samples'].reverse()
        with self.assertRaisesRegex(ValueError, 'Unordered'):
            export_profile(metrics)
        metrics['presentation'] = None
        with self.assertRaisesRegex(ValueError, 'no supported presentation'):
            export_profile(metrics)

    def test_phase_profile_pairs_delayed_gpu_timing_and_deduplicates_stale_samples(self):
        metrics = snapshot()
        first, second, third = metrics['presentation']['samples']
        first['detail'] = {'submission': 1, 'cpu': {'frame_to_present_us': 1600, 'record_commands_us': 150}}
        second['detail'] = {'submission': 2, 'cpu': {'frame_to_present_us': 2800, 'acquire_image_us': 400},
                            'gpu': {'submission': 1, 'total_ms': 3.5, 'shadow_and_setup_ms': 1.25}}
        third['detail'] = {'submission': 3, 'cpu': {'frame_to_present_us': 1300, 'frame_fence_wait_us': 800},
                           'gpu': second['detail']['gpu']}
        report = export_profile(metrics)
        self.assertEqual(report['traceEvents'][1]['args']['gpu_timing'], {
            'submission': 1, 'total_ms': 3.5, 'shadow_and_setup_ms': 1.25, 'color_and_post_ms': 2.25})
        self.assertEqual(report['metadata']['samples_with_frame_detail'], 3)
        self.assertEqual(report['metadata']['cpu_phases_us']['acquire_image_us']['p95'], 400)
        self.assertEqual(report['traceEvents'][1]['args']['outside_frame_capture_us'], 197200)
        self.assertEqual(report['metadata']['gpu_submission_intervals_ms']['total_ms']['samples'], 1)
        second['detail']['gpu']['submission'] = 2
        with self.assertRaisesRegex(ValueError, 'earlier submission'):
            export_profile(metrics)

    def test_previous_frame_fence_samples_stay_separate_from_cpu_durations(self):
        metrics = snapshot()
        fences = {'acquisition_signaled': True, 'submission_signaled': False}
        metrics['presentation']['samples'][1]['detail'] = {
            'submission': 2, 'cpu': {'frame_to_present_us': 92500, 'mesh_fence_wait_us': 89000},
            'previous_frame_fences': fences,
        }
        report = export_profile(metrics)
        self.assertEqual(report['traceEvents'][1]['args']['previous_frame_fences'], fences)
        self.assertEqual(report['metadata']['previous_frame_fences'], {
            'acquisition_signaled': {'samples': 1, 'signaled': 1},
            'submission_signaled': {'samples': 1, 'signaled': 0},
        })
        fences['submission_signaled'] = 1
        with self.assertRaisesRegex(ValueError, 'fence readiness'):
            export_profile(metrics)


if __name__ == '__main__':
    unittest.main()
