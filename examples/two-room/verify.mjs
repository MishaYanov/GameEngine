import assert from 'node:assert/strict';
import {execFileSync, spawnSync} from 'node:child_process';
import {cpSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';

export const root = resolve('target/two-room-a');
export const project = join(root, 'engine/examples/two-room/project');
const bin = join(root, 'build/debug');
const compiler = join(bin, 'compiler.exe');
const headless = join(bin, 'engine-headless.exe');

export const route = [
    ['', 'studio', 'Paint Empty', 'Seal gray', 0, false],
    ['W', 'studio', 'Paint Azure', 'Seal gray', 0, false],
    ['S', 'studio', 'Paint Azure', 'Seal Azure', 1, false],
    ['W', 'hall', 'Paint Azure', 'Hall arrived', 1, false],
    ['W', 'studio', 'Paint Azure', 'Seal Azure', 1, true],
    ['S', 'studio', 'Paint Azure', 'Seal Azure', 1, true],
];

export function state(status) {
    const {objective, detail, score, completed} = status.gameplay;
    return [status.scene_id, objective, detail, score, completed];
}

function replay(source, path) {
    const actions = [{type:'command', command:{type:'start_play'}}, {type:'tick'}];
    const trace = [];
    for (const [key, ...expected] of route) {
        if (key) {
            actions.push({type:'keyboard_input', keys:['Key' + key]}, {type:'tick'},
                {type:'keyboard_input', keys:[]}, {type:'tick', count:2});
        }
        writeFileSync(path, JSON.stringify({schema_version:5, actions}));
        const report = JSON.parse(execFileSync(headless, ['--project', source, '--replay', path]));
        const actual = state(report.play_status);
        assert.deepEqual(actual, expected);
        assert.ok(report.fixed_steps > 0);
        trace.push([actual, report.fixed_steps, report.state_hash]);
    }
    return trace;
}

if (import.meta.main) {
    const dir = mkdtempSync(join(root, 'checks-'));
    const source = join(project, 'project.json');
    const copy = join(dir, 'copy');
    cpSync(project, copy, {recursive:true});
    const manifest = join(copy, 'project.json');
    const data = JSON.parse(readFileSync(manifest));
    data.gameplay_module = 'missing_rules';
    writeFileSync(manifest, JSON.stringify(data));
    for (const [exe, args] of [[compiler, ['--stage', manifest, dir]], [headless, ['--project', manifest]]]) {
        const invalid = spawnSync(exe, args, {encoding:'utf8'});
        assert.equal(invalid.status, 1);
        assert.match(invalid.stderr, /Unsupported gameplay module .*missing_rules/);
    }
    delete data.gameplay_module;
    writeFileSync(manifest, JSON.stringify(data));
    const fallback = JSON.parse(execFileSync(headless, ['--project', manifest, '--steps', '2']));
    assert.equal(fallback.play_status.gameplay, null);
    execFileSync(compiler, ['--stage', manifest, dir]);
    const stage = join(dir, 'stage');
    mkdirSync(stage);
    execFileSync(compiler, ['--stage', source, stage]);
    const path = join(dir, 'route.json');
    const trace = replay(source, path);
    assert.deepEqual(replay(join(stage, data.name, 'project.json'), path), trace);
    console.log(JSON.stringify(trace));
}
