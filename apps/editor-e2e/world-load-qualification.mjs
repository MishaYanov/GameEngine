// Keep first-visit and repeated-visit samples separate and never turn missing timings into zeroes.
const metrics = [
    'openToPresentMs', 'selectionToHighlightMs', 'seamGpuFrameMs', 'seamViewportPollGapMs',
    'peakMainThreadFrameGapMs', 'nativeWorkingSetBytes', 'webViewJsHeapUsedBytes', 'gpuSceneAssetBytes',
    'nativeCpuMs', 'nativeQueueMs', 'nativeGpuPreparationMs', 'nativePresentationMs',
];

function percentile(ordered, quantile) {
    const index = (ordered.length - 1) * quantile;
    const lower = Math.floor(index);
    const upper = Math.ceil(index);
    return ordered[lower] + (ordered[upper] - ordered[lower]) * (index - lower);
}

export function summarizeByBuildAndCacheState(runs) {
    const groups = new Map();
    for (const run of runs) {
        const key = JSON.stringify([run.buildSha256, run.fixtureSha256, run.scenario, run.cacheState]);
        if (!groups.has(key)) groups.set(key, []);
        groups.get(key).push(run);
    }
    return [...groups.values()].map(group => {
        const [{buildSha256, fixtureSha256, scenario, cacheState}] = group;
        const qualified = group.filter(run => !run.failure);
        const measurements = Object.fromEntries(metrics.flatMap(metric => {
            const numbers = qualified.map(run => run[metric]).filter(Number.isFinite).sort((left, right) => left - right);
            if (!numbers.length) return [];
            return [[metric, {
                samples: numbers.length,
                min: numbers[0], max: numbers.at(-1),
                p50: percentile(numbers, .5), p95: percentile(numbers, .95),
            }]];
        }));
        return {
            buildSha256, fixtureSha256, scenario, cacheState, completed: qualified.length,
            failed: group.length - qualified.length, measurements
        };
    });
}
