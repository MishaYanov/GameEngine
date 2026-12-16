import {writeFile} from 'node:fs/promises';
import {basename, join} from 'node:path';
import {run} from 'node:test';
import {fileURLToPath} from 'node:url';
import {checkForeground} from './foreground-preflight.mjs';
import {requiredCases} from './required-cases.mjs';

const [suite, output] = process.argv.slice(2);
if (!['Core', 'Release', 'Foreground'].includes(suite) || !output) {
    throw new Error('Supply Core, Release, or Foreground and a result directory');
}
const selected = requiredCases(suite, process.env.GAME_ENGINE_EDITOR_E2E_DEMO === '1');
const files = Object.keys(selected).map(file => fileURLToPath(new URL(file, import.meta.url)));
const entries = Object.entries(selected).flatMap(([file, titles]) =>
    titles.map(title => [JSON.stringify([file, title]), {file, title, outcome: 'missing', durationMs: 0}]));
const cases = new Map(entries);
if (suite === 'Foreground' && (entries.length !== 19 || cases.size !== 19)) {
    throw new Error('Foreground requires exactly 19 distinct desktop cases');
}
if (suite === 'Foreground') await checkForeground();
const patterns = [...cases.values()].map(({title}) => new RegExp('^' + RegExp.escape(title) + '$'));
const errors = [];

for await (const {type, data} of run({files, concurrency: 1, testNamePatterns: patterns})) {
    if (type === 'test:stdout' && basename(data.file ?? '') === 'authoring-soak.test.mjs') {
        for (const line of data.message.split('\n')) {
            if (/^Authoring (cycles verified \d+|soak completed \d+ cycles in \d+ seconds)$/.test(line.trim())) {
                console.log(line.trim());
            }
        }
    }
    if (type !== 'test:pass' && type !== 'test:fail') continue;
    const file = basename(data.file ?? '');
    const result = cases.get(JSON.stringify([file, data.name]));
    if (!result) {
        if (type === 'test:fail') errors.push(String(data.details?.error?.stack ?? data.name).slice(0, 3500));
        continue;
    }
    if (result.outcome !== 'missing') {
        errors.push(`Duplicate required case ${file} / ${data.name}`);
        continue;
    }
    result.durationMs = data.details?.duration_ms ?? 0;
    result.outcome = type === 'test:fail' ? 'failed' : data.skip || data.todo ? 'skipped' : 'passed';
    if (result.outcome === 'failed') {
        const causes = [];
        let error = data.details?.error;
        while (error && causes.length < 6) {
            causes.push(error.stack ?? error.message ?? String(error));
            error = error.cause;
        }
        result.detail = causes.reverse().join('\n').slice(0, 3500);
    }
    console.log(`[${result.outcome}] ${result.title}`);
    if (result.detail) console.error(result.detail);
}

const results = [...cases.values()];
for (const result of results.filter(item => item.outcome === 'missing')) {
    console.error(`[missing] ${result.file} / ${result.title}`);
}
for (const [index, detail] of errors.entries()) {
    results.push({file: 'runner', title: `Test runner failure ${index + 1}`, outcome: 'failed', durationMs: 0, detail});
}
const failures = results.filter(item => item.outcome !== 'passed').length;
const xml = value => String(value).replace(/[\u0000-\u0008\u000b\u000c\u000e-\u001f]/g, '')
    .replace(/[&<>"']/g, char => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&apos;'})[char]);
const testcases = results.map(({file, title, outcome, durationMs, detail}) => {
    const failure = outcome === 'passed' ? '' : `<failure message="${outcome}">${xml(detail ?? outcome)}</failure>`;
    return `  <testcase classname="${xml(file)}" name="${xml(title)}" time="${durationMs / 1000}">${failure}</testcase>`;
});
await writeFile(join(output, 'junit.xml'), [
    '<?xml version="1.0" encoding="UTF-8"?>',
    `<testsuite name="Windows Editor" tests="${results.length}" failures="${failures}">`,
    ...testcases,
    '</testsuite>',
].join('\n'), 'utf8');
await writeFile(join(output, 'cases.json'), JSON.stringify({required: cases.size, failures, results}, null, 2), 'utf8');
console.log(`Windows Editor: ${results.length - failures}/${cases.size} required cases passed`);
if (failures) process.exitCode = 1;
