import assert from 'node:assert/strict';
import {execFile, spawn} from 'node:child_process';
import {createHash} from 'node:crypto';
import {mkdir, readFile, readdir, realpath, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory} from './desktop.mjs';

const fileDialog = fileURLToPath(new URL('./playtest-file-dialog.py', import.meta.url));
const exec = promisify(execFile);

export async function choosePlaytestFile(pid, root, title, file) {
    const image = await realpath(join(packageDirectory, 'game-engine-editor.exe'));
    const {stdout} = await exec(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
        ['-B', fileDialog, String(pid), image, title, root, file], {timeout: 12000, windowsHide: true});
    assert.deepEqual(JSON.parse(stdout), {pid, title});
}

export async function installedPlaytest(installation, trace, evidence, {environment = {}, timeout = 60_000} = {}) {
    const path = join(installation, 'game.exe');
    const hash = async image => createHash('sha256').update(await readFile(image)).digest('hex');
    assert.equal(await hash(path), await hash(join(packageDirectory, 'release/player/game.exe')));
    const cwd = join(evidence, 'isolated-player');
    const paths = Object.fromEntries(['LOCALAPPDATA', 'APPDATA', 'TMP', 'TEMP', 'ENGINE_LOG_DIR'].map(key => [key, join(cwd, key.toLowerCase())]));
    await Promise.all(Object.values(paths).map(dir => mkdir(dir, {recursive: true})));
    const child = spawn(path, ['--replay-playtest', trace], {cwd, windowsHide: true, stdio: ['ignore', 'pipe', 'pipe'],
        env: {...process.env, ...paths, ...environment, ENGINE_LOG_MODE: 'debug', ENGINE_LOG_CONSOLE: '1'}});
    const exited = new Promise(resolve => {
        child.once('error', error => resolve({error}));
        child.once('close', code => resolve({code}));
    });
    const stdout = [];
    const stderr = [];
    child.stdout.on('data', bytes => stdout.push(bytes));
    child.stderr.on('data', bytes => stderr.push(bytes));
    try {
        const result = await Promise.race([exited, delay(timeout, {timeout: true}, {ref: false})]);
        const errors = Buffer.concat(stderr).toString('utf8');
        await writeFile(join(evidence, 'player-replay.stdout.log'), Buffer.concat(stdout));
        await writeFile(join(evidence, 'player-replay.stderr.log'), errors);
        assert.deepEqual(result, {code: 0}, errors.slice(-3500));
        const directory = paths.ENGINE_LOG_DIR;
        const output = Buffer.concat(stdout).toString('utf8').split(/\r?\n/).filter(line => line.startsWith('{')).at(-1);
        if (output) return {summary: JSON.parse(output), logs: directory};
        for (const name of await readdir(directory)) {
            const session = join(directory, name);
            for (const segment of (await readdir(session)).filter(file => /^\d+\.jsonl$/.test(file))) {
                const records = (await readFile(join(session, segment), 'utf8')).trim().split(/\r?\n/).filter(Boolean).map(JSON.parse);
                const report = records.find(record => record.component === 'game::playtest');
                if (report) return {summary: JSON.parse(report.message), logs: directory};
            }
        }
        throw new Error('The installed Player did not report the replay result');
    } finally {
        if (child.exitCode === null && child.pid !== undefined) child.kill();
        await Promise.race([exited, delay(1000)]);
    }
}
