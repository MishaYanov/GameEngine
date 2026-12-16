import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {createHash} from 'node:crypto';
import {access, mkdir, readdir, readFile, rename} from 'node:fs/promises';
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
const readJson = async path => JSON.parse(await readFile(path, 'utf8'));

async function blankProject(view, root, name) {
    await view.resize(1440, 900);
    await view.fill('#project-name', name);
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type=submit]');
    return view.waitFor(snapshot + '.then(s=>s.project.name===' + JSON.stringify(name) + ' && s)', 'blank project');
}

async function openBuilder(view) {
    await view.click('[role="tab"]', {label: 'World'});
    await view.click('editor-world-map button:enabled', {label: 'World Builder'});
}

async function drawLandmark(view) {
    await view.click(panel + ' button:enabled', {label: 'Forest Clearing'});
    await view.waitFor('document.querySelector("editor-world-builder .layer button[title=Wildflowers]")', 'forest layers');
    await view.click(panel + ' .layer button[title=Landmarks]');
    await view.click(panel + ' button:enabled', {label: 'Point'});
    // Forest Clearing spans [-32,32] × [-16,16]. Draw at world X=-5, Z=3.
    const point = await view.evaluate(`(() => {
        const box = document.querySelector('editor-world-drawing svg.plane').getBoundingClientRect();
        return {x:box.x + box.width * 27/64, y:box.y + box.height * 19/32};
    })()`);
    for (const type of ['mousePressed','mouseReleased']) {
        await view.send('Input.dispatchMouseEvent',{type, button:'left', clickCount:1, ...point});
    }
    await view.waitFor('document.querySelector("editor-world-builder .layer button[title=Landmarks]")?.textContent.includes("1")','drawn landmark');
}

async function saveFromWorld(view) {
    await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
    await view.click('workspace-toolbar button[aria-label="Save All"]');
    return view.waitFor(snapshot + '.then(s=>!s.dirty && !s.project_dirty && s)', 'saved world');
}

async function startupScene(project) {
    const manifest = await readJson(join(project, 'project.json'));
    const scene = manifest.scenes.find(item => item.id === manifest.startup_scene_id);
    assert.ok(scene, 'resolvable startup scene');
    return readJson(join(project, 'assets', scene.asset_path));
}

async function exportPlayer(view, root, expectedRevision) {
    const destination = join(root, 'output');
    await mkdir(destination);
    const build = await view.invoke('editor_prepare_project_build', {destination, expectedRevision});
    const output = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
    await assert.rejects(access(join(output.path, 'authoring')), {code: 'ENOENT'});
    return output.path;
}

async function smokePlayer(root, project, output) {
    await rename(project, join(root, 'offline-source'));
    const cwd = join(root, 'independent');
    await mkdir(cwd);
    const result = await promisify(execFile)(join(output, 'game.exe'), ['--smoke-test'], {
        cwd, windowsHide: true, timeout: 45_000,
        env: {...process.env, APPDATA: cwd, LOCALAPPDATA: cwd, TEMP: cwd, TMP: cwd, ENGINE_LOG_DIR: cwd},
    });
    assert.match(result.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
}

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
            const initial = await blankProject(view, root, name);
            await openBuilder(view);
            await drawLandmark(view);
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
            await openBuilder(view);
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
            output = await exportPlayer(view, root, current.revision);
        },{openSample:false});
        await smokePlayer(path, project, output);
        t.diagnostic(JSON.stringify(metrics));
    });

test('World Builder protects equivalent sphere footprints and permits an offset trigger',
    {skip: !enabled, timeout: 180_000}, async () => {
        let path, project, output;
        await withEditor('world-footprint', async ({view, root}) => {
            path = root;
            project = join(root, 'Footprints');
            await blankProject(view, root, 'Footprints');
            const action = label => view.click(panel + ' button:enabled', {label});
            const execute = async command => view.invoke('editor_execute_incremental', {
                request: {expected_revision: (await view.invoke('editor_snapshot')).revision, command},
            });
            await execute({type: 'create_empty'});
            const parent = (await view.invoke('editor_snapshot')).selection[0];
            await execute({type: 'rename', key: parent, name: 'Sphere Parent'});
            await execute({type: 'create_empty'});
            const child = (await view.invoke('editor_snapshot')).selection[0];
            await execute({type: 'reparent', key: child, parent, keep_world: true});
            const collider = (scene, key) => scene.entities.find(e => e.key === key)
                .components.find(c => c.data.kind === 'collider').data.collider;
            const placeSphere = async (key, delta, offset, sensor) => {
                await execute({type: 'translate_selection', delta, snap: false});
                await execute({type: 'set_collider', key, collider: {
                    kind: 'sphere', radius: 1, offset: [offset, .5, 0], interaction: {sensor},
                }});
                const {shapes} = await view.invoke('editor_collisions');
                const sphere = shapes.find(s => s.entity === key);
                assert.deepEqual(sphere.center, [-5, .5, 3]);
                assert.equal(sphere.radius, 1);
            };
            const generate = async active => {
                const saved = await view.invoke('editor_save_all', {expectedRevision: (await view.invoke('editor_snapshot')).revision});
                const before = await startupScene(project);
                const solid = before.entities.find(e => e.key === child);
                assert.equal(solid.parent, parent);
                assert.equal(solid.active ?? true, true);
                assert.equal(before.entities.find(e => e.key === parent).active ?? true, active);
                assert.equal(collider(before, child).interaction?.sensor ?? false, false);

                // Start a fresh UI draft over each saved collider and draw the same landmark.
                await view.evaluate('window.leavingDraft = true; location.replace("/editor"); true');
                await view.waitFor('!window.leavingDraft && document.querySelector("editor-workspace")', 'refreshed workspace');
                await openBuilder(view);
                await drawLandmark(view);
                await action('Generate World');
                return {before, saved};
            };
            for (const [delta, offset] of [[[-5, 0, 3], 0], [[6, 0, 0], -6]]) {
                await placeSphere(child, delta, offset, false);
                const {before, saved} = await generate(true);
                assert.deepEqual(collider(before, child).offset, [offset, .5, 0]);
                await view.waitFor(`Array.from(document.querySelectorAll('editor-world-builder [role=alert]'))
                    .some(e => e.innerText.includes('overlaps protected object'))`, 'blocked by solid sphere');
                assert.ok(await view.evaluate(`Array.from(document.querySelectorAll('editor-world-builder button:disabled'))
                    .some(b=>b.innerText.trim()==='Apply Changes')`));
                assert.equal((await view.invoke('editor_snapshot')).revision, saved.revision);
                assert.deepEqual(await startupScene(project), before);
            }
            await view.click('workspace-tabs [role="tab"]', {label: 'Scene'});
            await view.click('scene-entities-panel [role="treeitem"][data-key=' + JSON.stringify(parent) + ']');
            await view.waitFor('document.querySelector("inspector-panel .object-identity h3")?.textContent.trim() === "Sphere Parent"',
                'sphere parent in Inspector');
            await view.click('inspector-panel .activation input:checked');
            await view.waitFor(snapshot + '.then(s => s.document.entities.find(e => e.key === ' +
                JSON.stringify(parent) + ').active === false)', 'disabled sphere parent');
            const inactive = await generate(false);
            assert.deepEqual(collider(inactive.before, child).offset, [-6, .5, 0]);
            await view.waitFor(ready, 'inactive parent allows the landmark');

            // An independently active trigger at the same point should still permit placement.
            await execute({type: 'create_empty'});
            const trigger = (await view.invoke('editor_snapshot')).selection[0];
            await placeSphere(trigger, [1, 0, 3], -6, true);
            const {before} = await generate(false);
            assert.equal(before.entities.find(e => e.key === trigger).parent ?? null, null);
            assert.equal(collider(before, trigger).interaction.sensor, true);
            await view.waitFor(ready, 'trigger allows the landmark');
            await action('3D Preview');
            await view.waitFor(viewport + '.then(s=>s.visible && !s.error && s.draw_calls>0 && s.triangles>1000)', 'trigger preview');
            await action('Close 3D');
            await action('Apply Changes');
            await view.waitFor(snapshot + '.then(s=>s.document.entities.some(e=>e.name==="crate"))', 'applied landmark');
            await saveFromWorld(view);
            const scene = await startupScene(project);
            const crate = scene.entities.find(e => e.name === 'crate');
            assert.deepEqual([crate.transform.position[0], crate.transform.position[2]], [-5, 3]);
            for (const key of [parent, child, trigger]) {
                assert.deepEqual(scene.entities.find(e => e.key === key), before.entities.find(e => e.key === key));
            }
            await view.click('workspace-toolbar button:enabled', {label: 'Play'});
            await view.waitFor(snapshot + '.then(s => s.mode === "play" && !s.paused)', 'Play with inactive parent');
            await view.waitFor(viewport + '.then(s => s.visible && !s.error && s.draw_calls > 0 && s.triangles > 1000)',
                'native frame with applied forest');
            const {contacts} = await view.invoke('editor_collisions');
            assert.ok(contacts.every(({a, b}) => a !== child && b !== child), 'inactive solid has no contacts');
            assert.ok(contacts.some(({a, b, sensor}) => sensor && [a, b].includes(trigger) && [a, b].includes(crate.key)),
                'the independent trigger still detects the placed crate');
            await view.click('workspace-toolbar button:enabled', {label: 'Stop'});
            const stopped = await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty && s)', 'unchanged forest');
            assert.deepEqual(await startupScene(project), scene);
            output = await exportPlayer(view, root, stopped.revision);
            // The compiler strips editor organization when projecting the runtime scene.
            const {organization, ...runtimeScene} = scene;
            assert.match(organization.world_revision, /^[a-f0-9]{64}$/);
            assert.deepEqual(await startupScene(output), runtimeScene);
        }, {openSample: false});
        await smokePlayer(path, project, output);
    });

async function riverRecipe(project, river) {
    const scene = await startupScene(project);
    const entity = scene.entities.find(e => e.key === river.key);
    const surface = entity.components.find(c => c.data.kind === 'water_surface');
    assert.equal(surface.enabled, true);
    const id = surface.data.settings.asset_id;
    assert.equal(id, river.water_surface.settings.asset_id);
    const catalog = await readJson(join(project, 'assets', 'asset-catalog.json'));
    const recipe = catalog.assets.find(asset => asset.id === id);
    assert.equal(recipe.kind, 'water_recipe');
    const bytes = await readFile(join(project, 'assets', recipe.path));
    assert.equal(createHash('sha256').update(bytes).digest('hex'), recipe.fingerprint);
    assert.equal(JSON.parse(bytes.toString('utf8')).shape.kind, 'river');
    return bytes;
}

test('World Builder draws the Crossroads river before Apply and preserves it in the exported Player',
    {skip: !enabled, timeout: 180_000}, async t => {
        let path, project, output;
        await withEditor('world-river', async ({view, root}) => {
            path = root;
            project = join(root, 'River');
            const initial = await blankProject(view, root, 'River');
            const before = await startupScene(project);
            const action = label => view.click(panel + ' button:enabled', {label});
            await openBuilder(view);
            await action('Crossroads');
            await action('Generate World');
            await view.waitFor(ready, 'Crossroads review');
            await action('3D Preview');
            const rendered = viewport + '.then(s=>s.visible && !s.error && s.triangles>1000 && s.water_draw_calls===1 && s)';
            const preview = await view.waitFor(rendered, 'native river preview');
            assert.equal((await view.invoke('editor_snapshot')).revision, initial.revision);
            assert.deepEqual(await startupScene(project), before);
            await action('Close 3D');
            await action('Apply Changes');
            const applied = await view.waitFor(snapshot + '.then(s=>s.document.entities.some(e=>e.water_surface?.enabled) && s)', 'applied river');
            assert.equal(applied.revision, initial.revision + 1);
            const river = applied.document.entities.find(e => e.water_surface?.enabled);
            const saved = await saveFromWorld(view);
            const bytes = await riverRecipe(project, river);
            const keys = saved.document.entities.filter(e => e.terrain_tile).map(e => e.key);
            await view.invoke('editor_execute_incremental', {
                request: {expected_revision: saved.revision, command: {type: 'select', keys}},
            });
            for (const action of [{type: 'orient', orientation: 'top'}, {type: 'frame_selection'}]) {
                await view.invoke('editor_viewport_action', {action});
            }
            const scene = await view.waitFor(rendered, 'river over the framed terrain');
            t.diagnostic(JSON.stringify({previewWaterDraws: preview.water_draw_calls, sceneWaterDraws: scene.water_draw_calls}));
            output = await exportPlayer(view, root, (await view.invoke('editor_snapshot')).revision);
            assert.deepEqual(await riverRecipe(output, river), bytes);
        }, {openSample: false});
        await smokePlayer(path, project, output);
    });
