import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, rename} from 'node:fs/promises';
import {join} from 'node:path';
import {promisify} from 'node:util';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const skip = process.platform !== 'win32' || !packageDirectory;
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const plan = 'editor-project-plan';
const builder = 'editor-world-builder';

async function choose(view, selector, index, value) {
    const select = 'document.querySelectorAll(' + JSON.stringify(selector) + ')[' + index + ']';
    await view.waitFor(select + '?.matches(":enabled")', 'editable ' + selector);
    await view.evaluate(`(() => {
        const field = ${select};
        field.value = ${JSON.stringify(value)};
        if (field.selectedIndex < 0) throw new Error('Missing profile or starter');
        field.dispatchEvent(new Event('change',{bubbles:true}));
        return true;
    })()`);
}

test('New project opens the chosen top-down setup for review and plays with a companion',
    {skip, timeout: 90_000}, () => withEditor('top-down-setup', async ({view, root}) => {
        await view.resize(1280, 800);
        await view.fill('#project-name', 'Companion');
        await view.fill('#destination', root);
        await choose(view, '#game-profile', 0, 'top_down');
        await view.click('app-project-setup button[type=submit]');
        const panel = 'editor-game-builder';
        await view.waitFor('document.querySelector(\'editor-game-builder select[aria-label="Game profile"]\')?.value==="top_down"', 'selected profile');
        const initial = await view.invoke('editor_snapshot');
        assert.equal(initial.project.name, 'Companion');
        assert.ok(!initial.document.bindings.game_builder_npc);
        await view.click(panel + ' button:enabled', {label:'Review setup'});
        await view.waitFor('document.querySelector("editor-game-builder .review")', 'changes ready');
        assert.equal((await view.invoke('editor_snapshot')).revision, initial.revision);
        await view.click(panel + ' button:enabled', {label:'Apply Changes'});
        const scene = await view.waitFor(snapshot + '.then(s=>s.document.bindings.game_builder_npc && s)', 'companion');
        assert.equal(scene.revision, initial.revision + 1);
        assert.ok(scene.document.bindings.game_builder_avatar);
        await view.click(panel + ' button:enabled', {label:'Play Test'});
        await view.waitFor(snapshot + '.then(s=>s.mode==="play")', 'top-down play');
    }, {openSample:false}));

test('Plan a survival village, review the generated world and player, run gameplay checks and export',
    {skip,timeout:180_000}, async () => {
        let path, output;
        await withEditor('project-plan',async ({view,root}) => {
            path=root;
            await view.resize(1440,900);
            await view.fill('#project-name','Crossroads');
            await view.fill('#destination',root);
            await view.click('app-project-setup button[type=submit]');
            const initial = await view.waitFor(snapshot+'.then(s=>s.project.name==="Crossroads" && s)','blank scene');
            const openPlan = async () => {
                await view.click('button[aria-label="Agent"]');
                await view.click(plan+' button.toggle');
                await view.waitFor('document.querySelector("editor-project-plan .steps")','project plan');
            };
            await openPlan();
            await choose(view,plan+' select',0,'survival');
            await choose(view,plan+' select',1,'crossroads');
            await view.waitFor('Array.from(document.querySelectorAll("editor-project-plan button:enabled")).some(b=>b.textContent.trim()==="Open crossroads in World Builder")','distinct Crossroads map');
            assert.equal((await view.invoke('editor_snapshot')).revision,initial.revision);
            await choose(view,plan+' select',1,'village');
            await view.click(plan+' button:enabled',{label:'Open village in World Builder'});
            await view.waitFor('document.querySelector(\'editor-world-builder .layer button[title="Village houses"]\')','village');
            await view.click(builder+' header input[type=checkbox]');
            const approve = 'Array.from(document.querySelectorAll("editor-world-builder button:enabled")).some(b=>b.textContent.trim()==="Apply Changes")';
            await view.waitFor('document.querySelector("editor-world-builder footer")?.textContent.includes("placements")','live preview');
            await view.click(builder+' nav button',{label:'Review'});
            await view.waitFor(approve,'unblocked village');
            assert.equal((await view.invoke('editor_snapshot')).revision,initial.revision);
            await view.capture(join(root,'village.png'));
            await view.click(builder+' button:enabled',{label:'Apply Changes'});
            const village = await view.waitFor(snapshot+'.then(s=>s.revision>'+initial.revision+' && s)','reviewed world');
            assert.equal(village.revision, initial.revision + 1);
            assert.equal(village.document.entities.filter(e=>['cottage','workshop'].includes(e.name)).length,8);
            await view.click('workspace-tabs [role="tab"]',{label:'Scene'});
            // Exercise scene history, not the World Builder drawing history.
            await view.click('workspace-toolbar button:enabled', {label:'Undo'});
            const undone = await view.waitFor(snapshot+'.then(s=>s.revision>'+village.revision+' && s)','undo entire village');
            assert.deepEqual(undone.document, initial.document);
            await view.click('workspace-toolbar button:enabled', {label:'Redo'});
            const world = await view.waitFor(snapshot+'.then(s=>s.revision>'+undone.revision+' && s)','restore village');
            assert.deepEqual(world.document, village.document);
            await openPlan();
            assert.equal(await view.evaluate('document.querySelector("editor-project-plan select").value'),'survival');
            await view.click(plan+' editor-gameplay-checks input[type=checkbox]');
            const review = await view.waitFor('Array.from(document.querySelectorAll("editor-project-plan button")).find(b=>b.innerText.includes("setup steps"))?.innerText','review next steps');
            await view.click(plan+' button:enabled',{label:review});
            await view.waitFor('document.querySelector(\'editor-game-builder select[aria-label="Game profile"]\')?.value==="survival"','survival profile');
            await view.click('editor-game-builder button:enabled',{label:'Apply Changes'});
            const playable = await view.waitFor(snapshot+'.then(s=>s.revision>'+world.revision+' && s)','player added');
            assert.equal(playable.revision, world.revision + 1);
            const generated = scene => scene.document.entities.filter(entity => entity.key.startsWith('wb-'));
            assert.ok(generated(world).length > 8);
            assert.deepEqual(generated(playable), generated(world), 'player setup preserves the reviewed village');
            assert.ok(playable.document.entities.some(e=>e.name==='Supply pack'));
            await openPlan();
            await view.waitFor('document.querySelector("editor-project-plan editor-gameplay-checks .check")','automatic checks');
            await view.capture(join(root,'checks.png'));
            assert.equal(await view.evaluate('document.querySelector("editor-project-plan editor-gameplay-checks [role=status]").textContent.trim()'),'Gameplay checks · passed');
            assert.match(await view.evaluate('document.querySelector("editor-project-plan editor-gameplay-checks").innerText'),/Supply pickup/);
            const current=await view.invoke('editor_snapshot');
            assert.equal(current.revision,playable.revision);
            assert.equal(current.mode,'edit');
            assert.deepEqual(current.document,playable.document);
            const saved=await view.invoke('editor_save_all',{expectedRevision:current.revision});
            const destination=join(root,'out');
            await mkdir(destination);
            const build=await view.invoke('editor_prepare_project_build',{destination,expectedRevision:saved.revision});
            output=await view.invoke('editor_finish_project_build',{buildId:build.build_id});
        },{openSample:false});
        await rename(join(path,'Crossroads'),join(path,'source-offline'));
        const cwd=join(path,'independent');
        await mkdir(cwd);
        const result=await promisify(execFile)(join(output.path,'game.exe'),['--smoke-test'],{
            cwd,windowsHide:true,timeout:45000,
            env:{...process.env,APPDATA:cwd,LOCALAPPDATA:cwd,TEMP:cwd,TMP:cwd,ENGINE_LOG_DIR:cwd},
        });
        assert.match(result.stdout,/GAME_STARTUP_SMOKE_OK mode=player/);
    });
