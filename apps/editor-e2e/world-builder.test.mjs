import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {access, mkdir, readdir, rename} from 'node:fs/promises';
import {join} from 'node:path';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const enabled = process.platform === 'win32' && Boolean(packageDirectory);
const invoke = 'window.__TAURI_INTERNALS__.invoke';
const snapshot = invoke + '("editor_snapshot")';
const viewport = invoke + '("editor_viewport_status")';
const panel = 'editor-world-builder';
const ready = 'Array.from(document.querySelectorAll("editor-world-builder button:enabled")).some(b=>b.innerText.trim()==="Apply Changes")';

async function workingSet(view, pid) {
    const heap = await view.send('Runtime.getHeapUsage');
    const {stdout} = await promisify(execFile)('powershell.exe',
        ['-NoProfile', '-NonInteractive', '-Command', '(Get-Process -Id ' + Number(pid) + ').WorkingSet64'],
        {windowsHide:true, timeout:5000});
    const bytes = Number(stdout.trim());
    assert.ok(Number.isSafeInteger(bytes) && bytes > 0);
    return {nativeBytes:bytes, jsBytes:heap.usedSize};
}

test('World Builder forest, native preview, reroll, undo, player setup, reopen and independent export',
    {skip: !enabled, timeout: 180_000}, async t => {
        let path, project, output;
        const metrics = {};
        await withEditor('world-builder', async ({view, root, pid}) => {
            path = root;
            const name = 'Forest run';
            project = join(root, name);
            const action = label => view.click(panel + ' button:enabled', {label});
            const game = label => view.click('editor-game-builder button:enabled', {label});
            const begin = async () => {
                await view.click('[role="tab"]', {label: 'World'});
                await view.click('editor-world-map button:enabled', {label: 'World Builder'});
            };
            await view.resize(1440, 900);
            await view.fill('#project-name', name);
            await view.fill('#destination', root);
            await view.click('app-project-setup button[type=submit]');
            const initial = await view.waitFor(snapshot + '.then(s=>s.project.name==="Forest run" && s)', 'blank project');
            await begin();
            await action('Forest Clearing');
            await view.waitFor('document.querySelector("editor-world-builder .layer button[title=Wildflowers]")', 'forest layers');
            await view.click(panel + ' .layer button[title=Landmarks]');
            await action('Point');
            const point = await view.evaluate(`(() => {
                const box = document.querySelector('editor-world-drawing svg.plane').getBoundingClientRect();
                return {x:box.x + box.width * 27/64, y:box.y + box.height * 19/32};
            })()`);
            for (const type of ['mousePressed','mouseReleased']) {
                await view.send('Input.dispatchMouseEvent',{type, button:'left', clickCount:1, ...point});
            }
            await view.waitFor('document.querySelector("editor-world-builder .layer button[title=Landmarks]")?.textContent.includes("1")','drawn landmark');
            await action('Undo');
            await view.waitFor('document.querySelector("editor-world-builder .layer button[title=Landmarks]")?.textContent.includes("0")','drawing undo');
            await action('Redo');
            await view.click(panel + ' .layer button[title="Stone walls"]');
            await view.click(panel + ' .drawings button[title=perimeter]');
            await view.click('editor-world-inspector summary', {label:'6 control points'});
            await action('Segment 1');
            const segmentChoice = `Array.from(document.querySelectorAll('editor-world-inspector label'))
                .find(l=>l.textContent.trim().startsWith('Override bucket'))?.querySelector('select')`;
            await view.waitFor(`(${segmentChoice})?.value === ''`, 'inherited first wall segment');
            await view.evaluate(`(() => {
                const select = ${segmentChoice};
                select.value = 'fence';
                select.dispatchEvent(new Event('change', {bubbles:true}));
                return true;
            })()`);
            await view.waitFor(`(${segmentChoice})?.value === 'fence'`, 'wood fence override');
            await view.capture(join(root, 'canvas.png'));
            metrics.before = await workingSet(view,pid);
            await view.evaluate(`(() => {
                const sample = window.builderFrames = {active:true,gaps:[]};
                let last = performance.now();
                function tick(now) {
                    if (!sample.active) return;
                    if (now>last) sample.gaps.push(now-last);
                    last=now;
                    requestAnimationFrame(tick);
                }
                requestAnimationFrame(tick);
                return true;
            })()`);
            let start = performance.now();
            await action('Generate World');
            await view.waitFor(ready, 'a valid world preview');
            metrics.previewMs = performance.now() - start;
            assert.equal((await view.invoke('editor_snapshot')).revision, initial.revision);
            await action('3D Preview');
            const scene = await view.waitFor(viewport + '.then(s=>s.visible && s.draw_calls>0 && s.triangles>1000 && s)', 'native 3D preview');
            assert.equal(scene.error, null);
            metrics.triangles = scene.triangles;
            metrics.instances = scene.instances;
            metrics.drawCalls = scene.draw_calls;
            metrics.review = await workingSet(view,pid);
            await action('Close 3D');
            assert.equal((await view.invoke('editor_snapshot')).revision, initial.revision);
            start = performance.now();
            await action('Apply Changes');
            const forest = await view.waitFor(snapshot + '.then(s=>s.revision>' + initial.revision + ' && s)', 'one world edit');
            assert.equal(forest.revision, initial.revision + 1);
            metrics.applyMs = performance.now() - start;
            const gaps = await view.evaluate('window.builderFrames.active=false; window.builderFrames.gaps');
            gaps.sort((a,b)=>a-b);
            metrics.webviewGapMs = {count:gaps.length,p50:gaps[Math.floor(gaps.length/2)],p95:gaps[Math.floor(gaps.length*.95)],max:gaps.at(-1)};
            metrics.applied = await workingSet(view,pid);
            const managed = scene => scene.document.entities.filter(e=>e.key.startsWith('wb-'));
            assert.ok(managed(forest).length > 30);
            assert.equal(managed(forest).filter(e=>e.terrain_tile).length, 2);
            const gate = managed(forest).find(e=>e.name==='gate');
            assert.ok(gate);
            const hasFence = (doc, z) => managed(doc).some(e =>
                e.name === 'fence' && Math.abs(e.transform.position[2] - z) < 0.01);
            assert.ok(hasFence(forest, -5.5), 'new fence override');
            assert.ok(hasFence(forest, 5.5), 'existing fence on opposite side');
            assert.ok(managed(forest).some(e=>e.name==='crate'),'newly drawn landmark');
            await view.click(panel + ' .layer button[title=Wildflowers]');
            await view.click(panel + ' .drawings button[title=wildflowers]');
            await action('Reroll selection');
            await view.waitFor(ready, 'rerolled preview');
            await action('Apply Changes');
            const changed = await view.waitFor(snapshot + '.then(s=>s.revision>' + forest.revision + ' && s)', 'selective reroll');
            assert.deepEqual(managed(changed).find(e=>e.key===gate.key),gate);
            assert.notDeepEqual(managed(changed),managed(forest));
            await view.click('workspace-toolbar button:enabled', {label:'Undo'});
            const restored = await view.waitFor(snapshot + '.then(s=>s.revision>' + changed.revision + ' && s)', 'undo');
            assert.deepEqual(managed(restored),managed(forest));
            await action('Library');
            await action('Save blueprint');
            await view.waitFor('document.querySelector("editor-world-builder .settings")?.innerText.includes("Update blueprint")', 'saved recipe');
            assert.equal((await readdir(join(project,'authoring','worlds'))).length,1);
            await view.click(panel+' .settings nav button',{label:'World'});
            await action('Set up player in Game Builder');
            await view.waitFor('Number(document.querySelector("editor-game-builder editor-builder-step .axes input")?.value) === -8', 'forest spawn handoff');
            await game('Review changes (4)');
            await game('Apply Changes');
            const applied = await view.waitFor(snapshot + '.then(s=>s.revision>' + restored.revision + ' && s)', 'player setup');
            assert.ok(applied.document.entities.some(e=>e.player_controller && e.transform.position[0]===-8));
            assert.deepEqual(managed(applied),managed(restored));
            const saved = await view.invoke('editor_save_all',{expectedRevision:applied.revision});
            const reopened = await view.invoke('editor_open_project',{
                manifestPath:join(project,'project.json'), expectedRevision:saved.revision,discardUnsaved:false,
            });
            assert.equal(managed(reopened).length,managed(restored).length);
            assert.ok(hasFence(reopened, -5.5) && hasFence(reopened, 5.5));
            assert.deepEqual(managed(reopened).find(e => e.key === gate.key), gate);
            await view.evaluate('location.replace("/editor"); true');
            await view.waitFor('document.querySelector("editor-workspace")','reopened world');
            await begin();
            await action('Play Test');
            await view.waitFor(snapshot+'.then(s=>s.mode==="play")','Play');
            const played = await view.waitFor(viewport+'.then(s=>s.visible && s.triangles>100 && !s.error && s)','presented Player geometry');
            metrics.gpuMs = played.gpu_time_ms;
            metrics.play = await workingSet(view,pid);
            const samples = await view.evaluate(`(async () => {
                const samples = [];
                for (let i=0;i<45;i++) {
                    await new Promise(requestAnimationFrame);
                    const status = await window.__TAURI_INTERNALS__.invoke('editor_viewport_status');
                    if (status.gpu_time_ms!=null) samples.push(status.gpu_time_ms);
                }
                return samples;
            })()`);
            samples.sort((a,b)=>a-b);
            metrics.sampledGpuMs = {count:samples.length,p50:samples[Math.floor(samples.length/2)],p95:samples[Math.floor(samples.length*.95)],max:samples.at(-1)};
            await view.click('workspace-toolbar button:enabled',{label:'Stop'});
            const current = await view.waitFor(snapshot+'.then(s=>s.mode==="edit" && s)','Stop');
            const destination = join(root,'output');
            await mkdir(destination);
            const build = await view.invoke('editor_prepare_project_build',{destination,expectedRevision:current.revision});
            output = await view.invoke('editor_finish_project_build',{buildId:build.build_id});
            await assert.rejects(access(join(output.path,'authoring')),{code:'ENOENT'});
        },{openSample:false});
        await rename(project,join(path,'offline-source'));
        const cwd = join(path,'independent');
        await mkdir(cwd);
        const result = await promisify(execFile)(join(output.path,'game.exe'),['--smoke-test'],{
            cwd, windowsHide:true,timeout:45_000,
            env:{...process.env,APPDATA:cwd,LOCALAPPDATA:cwd,TEMP:cwd,TMP:cwd,ENGINE_LOG_DIR:cwd},
        });
        assert.match(result.stdout,/GAME_STARTUP_SMOKE_OK mode=player/);
        t.diagnostic(JSON.stringify(metrics));
    });
