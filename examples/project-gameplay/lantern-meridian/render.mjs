// Compare identical stationary views with one presentation setting changed at a time.
import assert from 'node:assert/strict';
import {execFileSync, spawn} from 'node:child_process';
import {mkdirSync, readFileSync, readdirSync} from 'node:fs';
import {join} from 'node:path';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {capture, captureEnvironment} from '../../../apps/editor-e2e/material-fixture.mjs';

export async function render(executable, cwd) {
    const frames = join(cwd, 'frames');
    const logs = join(cwd, 'logs');
    mkdirSync(frames, {recursive: true});
    const player = spawn(executable, [], {cwd, windowsHide: true, stdio: 'ignore',
        env: {...process.env, ...captureEnvironment(frames), VK_SCREENSHOT_FRAMES: '12',
            APPDATA: cwd, LOCALAPPDATA: cwd, ENGINE_LOG_DIR: logs, ENGINE_METRICS: '1'}});
    const exited = new Promise((resolve, reject) => {
        player.once('error', reject);
        player.once('exit', resolve);
    });
    try {
        const image = await capture(frames, -1);
        await delay(800);
        const helper = fileURLToPath(new URL('../../../apps/editor-e2e/native-pointer.py', import.meta.url));
        execFileSync(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python',
            ['-B', helper, String(player.pid), executable, 'player-route-close'], {timeout: 6000, windowsHide: true});
        assert.equal(await Promise.race([exited, delay(15000, -1, {ref: false})]), 0);
        const report = readdirSync(logs, {recursive: true}).find(file => /vulkan-metrics-\d+\.json$/.test(file));
        const {frame} = JSON.parse(readFileSync(join(logs, report)));
        assert.ok(frame.frames > 12);
        console.log(image.width, image.height, frame.frames, 'frames, last GPU time (ms)', frame.gpu_time_ms);
        return image;
    } finally {
        if (player.exitCode === null) player.kill();
    }
}

export function compare(label, a, b) {
    assert.equal(a.width, b.width);
    assert.equal(a.height, b.height);
    let changed = 0;
    // Exclude the HUD and borders. The ground occupies the bottom half of the first-person view.
    for (let y = Math.floor(a.height * .55); y < a.height * .85; y++) {
        for (let x = Math.floor(a.width * .15); x < a.width * .85; x++) {
            const i = (y * a.width + x) * 3;
            if ([0, 1, 2].some(c => Math.abs(a.pixels[i + c] - b.pixels[i + c]) > 2)) changed++;
        }
    }
    console.log(label, changed, 'changed pixels');
    assert.ok(changed > a.width * a.height * .001, label);
}
