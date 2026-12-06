"""Export bounded Vulkan presentation telemetry as a local performance trace."""

import argparse
from collections import Counter
import json
from math import isfinite
from pathlib import Path
from statistics import median

from compare_playtrace import read_local_json
from measure_scene_load import PHASES, log_records, require_timing


MAX_METRICS_BYTES = 32 * 1024 * 1024
MAX_SAMPLES = 8192
CPU_PHASES = (
    'frame_to_present_us', 'player_update_us', 'prior_editor_update_us',
    'scene_prepare_us', 'renderer_prepare_us', 'frame_prepare_us',
    'frame_fence_wait_us', 'mesh_fence_wait_us', 'resource_fence_wait_us',
    'device_idle_wait_us', 'acquire_image_us', 'record_commands_us', 'queue_submit_us',
)
FENCE_NAMES = ('acquisition_signaled', 'submission_signaled')


def unsigned(value, label):
    if type(value) is not int or not 0 <= value < 2**63:
        raise ValueError(f'{label} must be a nonnegative integer')
    return value


def number(value):
    if type(value) not in (int, float) or not 0 <= value <= 1e12 or not isfinite(value):
        raise ValueError('GPU timing must be finite and nonnegative')
    return value


def summarize(values):
    ordered = sorted(values)
    if not ordered:
        return {'samples': 0}
    return {
        'samples': len(ordered),
        'median': median(ordered),
        'p95': ordered[(95 * len(ordered) + 99) // 100 - 1],
        'max': ordered[-1],
    }


def resource_summary(metrics):
    sizes = Counter()
    for resource in metrics.get('resources', []):
        kind = resource.get('kind')
        if not isinstance(kind, str) or len(kind) > 64 or not kind.isprintable():
            raise ValueError('Invalid inventory resource kind')
        if resource.get('released_ms') is None:
            sizes[kind] += unsigned(resource.get('allocation_bytes'), 'Allocation size')
    totals = metrics['totals']
    return {
        'snapshot_unix_ms': unsigned(metrics['updated_ms'], 'Snapshot timestamp'),
        'inventory_available': metrics['inventory_available'] is True,
        'inventory_truncated': metrics['inventory_truncated'] is True,
        'live_allocation_bytes': unsigned(totals['allocation_bytes'], 'Live allocation total'),
        'peak_allocation_bytes': unsigned(totals['peak_allocation_bytes'], 'Peak allocations'),
        'inventory_allocation_bytes_by_kind': dict(sorted(sizes.items())),
    }


def scene_loads(paths, metrics, start, stop):
    events = []
    seen = set()
    for path, line, row in log_records(paths):
        if (row.get('component') != 'scene_load' or row.get('process_id') != metrics['process_id']
                or row.get('session_id') != metrics['session_id']):
            continue
        try:
            end = unsigned(row['timestamp_ms'], 'Load timestamp')
            if (start is not None and end < start) or (stop is not None and end > stop):
                continue
            event = require_timing(row.get('message'))
            request = event['request_id']
            if request in seen or len(seen) == MAX_SAMPLES:
                raise ValueError('Duplicate or excessive scene-load records')
            seen.add(request)
            events.append((end * 1000 - event['elapsed_us'], event))
        except (KeyError, ValueError) as error:
            raise ValueError(f'{path.name}:{line}: {error}') from error
    return events


def scene_load_trace(loads, origin, pid):
    events = []
    for timestamp, load in loads:
        start = timestamp - origin
        metadata = {key: load[key] for key in ('request_id', 'scope', 'outcome')}
        events.append({'name': 'Scene load', 'ph': 'X', 'pid': pid, 'tid': 2,
                       'ts': start, 'dur': load['elapsed_us'], 'args': metadata})
        for phase in PHASES:
            duration = load[phase]
            if duration is None:
                break
            events.append({'name': phase.removesuffix('_us'), 'ph': 'X', 'pid': pid, 'tid': 2,
                           'ts': start, 'dur': duration, 'args': metadata})
            start += duration
    return events


def frame_detail(value, prior_submission):
    submission = unsigned(value['submission'], 'Submission ID')
    if submission <= prior_submission:
        raise ValueError('Unordered frame submission IDs')
    cpu = value['cpu']
    if not isinstance(cpu, dict) or 'frame_to_present_us' not in cpu or cpu.keys() - set(CPU_PHASES):
        raise ValueError('Invalid host frame phases')
    cpu = {name: unsigned(duration, name) for name, duration in cpu.items()}
    fences = value.get('previous_frame_fences')
    if fences is not None and (not isinstance(fences, dict) or fences.keys() - set(FENCE_NAMES)
                               or any(type(signaled) is not bool for signaled in fences.values())):
        raise ValueError('Invalid previous-frame fence readiness')
    gpu = value.get('gpu')
    if gpu is None:
        return submission, cpu, None, fences
    gpu_submission = unsigned(gpu['submission'], 'GPU submission ID')
    if gpu_submission == 0 or gpu_submission >= submission:
        raise ValueError('GPU timing must identify an earlier submission')
    total = number(gpu['total_ms'])
    paired = {'submission': gpu_submission, 'total_ms': total}
    if 'shadow_and_setup_ms' in gpu:
        prefix = number(gpu['shadow_and_setup_ms'])
        if prefix > total:
            raise ValueError('GPU shadow/setup interval exceeds the full command buffer time')
        paired['shadow_and_setup_ms'] = prefix
        paired['color_and_post_ms'] = total - prefix
    return submission, cpu, paired, fences


def export_profile(metrics, start=None, stop=None, logs=()):
    if metrics.get('schema_version') != 1 or not isinstance(metrics.get('presentation'), dict):
        raise ValueError('This metrics snapshot has no supported presentation capture')
    samples = metrics['presentation']['samples']
    if not isinstance(samples, list) or len(samples) > MAX_SAMPLES:
        raise ValueError('Invalid presentation sample count')
    if start is not None and stop is not None and start > stop:
        raise ValueError('Start time must be before or equal to stop time')
    process = unsigned(metrics['process_id'], 'Process ID')
    selected = []
    previous = -1
    for sample in samples:
        timestamp = unsigned(sample['unix_ms'], 'Presentation timestamp')
        if timestamp < previous:
            raise ValueError('Unordered presentation timestamps')
        previous = timestamp
        if (start is None or timestamp >= start) and (stop is None or timestamp <= stop):
            selected.append(sample)
    if not selected:
        raise ValueError('No presentation samples in the selected window')
    loads = scene_loads(logs, metrics, start, stop) if logs else []
    origin = min(selected[0]['unix_ms'], min((timestamp // 1000 for timestamp, _ in loads), default=selected[0]['unix_ms']))
    events = []
    observations = []
    submission = 0
    detailed = []
    fence_samples = {name: [] for name in FENCE_NAMES}
    gpu_by_submission = {}
    for index, sample in enumerate(selected):
        timestamp = sample['unix_ms']
        gap = sample.get('gap_us')
        queue = unsigned(sample['queue_present_us'], 'Vulkan queue call duration')
        gpu = sample.get('gpu_time_ms')
        observation = {
            'unix_ms': timestamp,
            'queue_present_us': queue,
        }
        if index > 0 and gap is not None:
            observation['host_gap_us'] = unsigned(gap, 'Presentation interval')
        if gpu is not None:
            observation['latest_gpu_ms'] = number(gpu)
        if sample.get('detail') is not None:
            submission, cpu, paired_gpu, fences = frame_detail(sample['detail'], submission)
            observation['submission'] = submission
            observation['cpu_us'] = cpu
            detailed.append(cpu)
            if fences:
                observation['previous_frame_fences'] = fences
                for name, signaled in fences.items():
                    fence_samples[name].append(signaled)
            if index > 0 and gap is not None and gap >= cpu['frame_to_present_us']:
                observation['outside_frame_capture_us'] = gap - cpu['frame_to_present_us']
            if paired_gpu is not None:
                source = paired_gpu['submission']
                if gpu_by_submission.setdefault(source, paired_gpu) != paired_gpu:
                    raise ValueError('Inconsistent GPU timings for the same submission')
                observation['gpu_timing'] = paired_gpu
        events.append({
            'name': 'Vulkan present sample', 'ph': 'i', 's': 't',
            'pid': process, 'tid': 1, 'ts': (timestamp - origin) * 1000,
            'args': observation,
        })
        observations.append(observation)
    gaps = [row for row in observations if 'host_gap_us' in row]
    return {
        'traceEvents': sorted(events + scene_load_trace(loads, origin * 1000, process), key=lambda event: event['ts']),
        'metadata': {
            'schema_version': 1,
            'device_id': unsigned(metrics['device_id'], 'Vulkan device ID'),
            'unix_origin_ms': origin,
            'discarded_samples': unsigned(metrics['presentation']['discarded_samples'], 'Discarded samples'),
            'host_gaps_us': summarize(row['host_gap_us'] for row in gaps),
            'queue_present_us': summarize(row['queue_present_us'] for row in observations),
            'latest_gpu_ms': summarize(row['latest_gpu_ms'] for row in observations if 'latest_gpu_ms' in row),
            'samples_with_frame_detail': len(detailed),
            'outside_frame_capture_us': summarize(row['outside_frame_capture_us'] for row in observations if 'outside_frame_capture_us' in row),
            'cpu_phases_us': {phase: summarize(row[phase] for row in detailed if phase in row) for phase in CPU_PHASES},
            'previous_frame_fences': {
                name: {'samples': len(values), 'signaled': sum(values)} for name, values in fence_samples.items()
            },
            'gpu_submission_intervals_ms': {
                phase: summarize(row[phase] for row in gpu_by_submission.values() if phase in row)
                for phase in ('total_ms', 'shadow_and_setup_ms', 'color_and_post_ms')
            },
            'longest_host_gaps': sorted(gaps, key=lambda row: row['host_gap_us'], reverse=True)[:10],
            'memory': resource_summary(metrics),
            'scene_loads': len(loads),
            'timing_scope': 'Host present events show measured CPU spans. Spans may overlap; prior Editor update runs in separate callbacks. Fence readiness is sampled before the combined wait. Outside-frame time is the host gap less the current capture, including scheduling and work after the previous present. GPU intervals name the earlier submission and use command-buffer timestamp boundaries rather than calibrated host timestamps. Scene load placement uses the terminal log timestamp. Display scanout is outside this capture.',
        },
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('metrics', type=Path)
    parser.add_argument('output', type=Path, help='New file for the performance trace')
    parser.add_argument('--from-unix-ms', type=int)
    parser.add_argument('--to-unix-ms', type=int)
    parser.add_argument('--scene-load-log', type=Path, action='append', default=[], help='Optional JSONL from the same process and engine session')
    args = parser.parse_args()
    try:
        metrics, _ = read_local_json(args.metrics, MAX_METRICS_BYTES)
        report = export_profile(metrics, args.from_unix_ms, args.to_unix_ms, args.scene_load_log)
        with args.output.open('x', encoding='utf-8') as output:
            json.dump(report, output, separators=(',', ':'), allow_nan=False)
            output.write('\n')
    except (AttributeError, KeyError, OSError, TypeError, ValueError) as error:
        parser.exit(1, f'Cannot export frame profile: {error}\n')


if __name__ == '__main__':
    main()
