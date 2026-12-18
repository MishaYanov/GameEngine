// Run from the checkout root after building the stock compiler and headless runner.
import assert from 'node:assert/strict';
import {execFileSync, spawnSync} from 'node:child_process';
import {cpSync, mkdirSync, readFileSync, renameSync, writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {bin, games, generate, packagedModule, state, workspace} from './fixtures.mjs';

const dir = workspace('replay');
const compiler = join(bin, 'compiler.exe');
const headless = join(bin, 'engine-headless.exe');
const stage = join(dir, 'stage');
mkdirSync(stage);

function checkMaterial(document, key, expected) {
    const entity = document.entities.find(entity => entity.key === key);
    const mesh = entity.components.find(c => c.data.kind === 'mesh_renderer');
    assert.deepEqual(mesh.data.material.base_color_factor, [...expected, 1], key);
}

function replay(game, root, prefix) {
    const route = join(dir, prefix + '.json');
    const actions = [{type: 'command', command: {type: 'start_play'}}, {type: 'tick', count: 2}];
    function capture(label) {
        writeFileSync(route, JSON.stringify({schema_version: 5, actions}));
        const output = join(dir, prefix + '-' + label + '.json');
        const report = JSON.parse(execFileSync(headless, [
            '--project', join(root, 'project.json'), '--replay', route, '--state-output', output,
        ]));
        return {report, document: JSON.parse(readFileSync(output))};
    }
    return game.steps.map(([key, ...expected], index) => {
        if (key) {
            actions.push({type: 'keyboard_input', keys: ['Key' + key]}, {type: 'tick'});
            if (game.steps[index - 1][1] === 'hall' && expected[0] === 'studio') {
                // Inspect the committed candidate before any fixed step in the new room.
                const entry = capture('return');
                assert.equal(entry.report.play_scene_id, 'studio');
                assert.equal(entry.report.simulation_tick, 0);
                checkMaterial(entry.document, 'seal', [.03, .38, .95]);
                checkMaterial(entry.document, 'bucket', [.2, .2, .2]);
            }
            actions.push({type: 'keyboard_input', keys: []}, {type: 'tick', count: 2});
        }
        const {report, document} = capture(index);
        const actual = state(report.play_status);
        assert.deepEqual(actual, expected);
        assert.ok(report.fixed_steps > 0);
        const [room, , , score] = actual;
        const values = report.gameplay_values;
        assert.equal((room === 'tower' ? values.step : values.rewards) ?? 0, score);
        if (room === 'studio' && index > 0) assert.equal(values.sample, 1);
        if (room === 'studio') {
            checkMaterial(document, 'seal', score ? [.03, .38, .95] : [.5, .5, .5]);
            checkMaterial(document, 'bucket', score ? [.2, .2, .2] : [.03, .38, .95]);
        } else if (room === 'tower') {
            game.settings.objects.forEach((lamp, i) =>
                checkMaterial(document, lamp, i < score ? [1, .64, .04] : [.12, .14, .2]));
        }
        return {actual, values, steps: report.fixed_steps, hash: report.state_hash};
    });
}

function negativeChecks(project) {
    const copy = join(dir, 'negative');
    cpSync(project, copy, {recursive: true});
    const manifest = join(copy, 'project.json');
    const scene = join(copy, 'assets/scenes/studio.json');
    const studio = JSON.parse(readFileSync(scene));
    studio.entities = studio.entities.filter(e => e.key !== 'seal');
    writeFileSync(scene, JSON.stringify(studio));
    const missing = spawnSync(headless, ['--project', manifest, '--replay', join(dir, 'paint-source.json')], {encoding: 'utf8'});
    assert.equal(missing.status, 1, missing.stderr);
    assert.match(missing.stderr, /seal|target.*missing/i);

    const data = JSON.parse(readFileSync(manifest));
    delete data.gameplay_settings;
    data.gameplay_module = 'missing_rules';
    writeFileSync(manifest, JSON.stringify(data));
    for (const [exe, args] of [[compiler, ['--stage', manifest, dir]], [headless, ['--project', manifest]]]) {
        const invalid = spawnSync(exe, args, {encoding: 'utf8'});
        assert.equal(invalid.status, 1);
        assert.match(invalid.stderr, /Unsupported gameplay module .*missing_rules/);
    }
    delete data.gameplay_module;
    writeFileSync(manifest, JSON.stringify(data));
    const fallback = JSON.parse(execFileSync(headless, ['--project', manifest, '--steps', '2']));
    assert.equal(fallback.play_status.gameplay, null);
    execFileSync(compiler, ['--stage', manifest, dir]);
}

const modules = new Set();
for (const game of games) {
    const source = generate(dir, game);
    const trace = replay(game, source, game.id + '-source');
    if (game.id === 'paint') negativeChecks(source);
    execFileSync(compiler, ['--stage', join(source, 'project.json'), stage]);
    renameSync(source, source + '-offline');
    const staged = join(stage, game.name);
    const wasm = packagedModule(staged);
    modules.add(wasm);
    assert.deepEqual(replay(game, staged, game.id + '-staged'), trace);
    console.log(JSON.stringify({name: game.name, wasm, trace}));
}
assert.equal(modules.size, games.length, 'Games must contain different Wasm modules');
