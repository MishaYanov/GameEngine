import {execFile} from 'node:child_process';
import {join} from 'node:path';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

// Probe the real Editor outside the measured routes. Activation is the only
// operation here. Each case must still verify its own Editor or Player HWND.
export async function checkForeground() {
    await withEditor('foreground-preflight', async ({view, pid}) => {
        await view.waitFor('window.__TAURI_INTERNALS__.invoke("editor_viewport_status")' +
            '.then(s => s.visible && s.draw_calls > 0 && !s.error)', 'the native preflight viewport');
        await view.send('Page.bringToFront').catch(() => undefined);
        console.log('Waiting up to four minutes for Windows to grant the disposable Editor foreground access.');
        const {stdout} = await promisify(execFile)(process.env.GAME_ENGINE_EDITOR_E2E_PYTHON || 'python', [
            '-B', fileURLToPath(new URL('./native-pointer.py', import.meta.url)), String(pid),
            join(packageDirectory, 'game-engine-editor.exe'), 'foreground-probe',
        ], {timeout: 250_000, windowsHide: true});
        const window = JSON.parse(stdout);
        if (window.pid !== pid || !window.viewport_visible) throw new Error('The preflight viewport changed');
        console.log('Confirmed foreground ownership. Starting the timed cases.');
    });
}
