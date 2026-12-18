// Run against the portable distribution using a disposable Editor profile and two fresh projects.
import assert from 'node:assert/strict';
import {join, resolve} from 'node:path';
import {readFileSync, writeFileSync} from 'node:fs';
import {digest, workspace} from './fixtures.mjs';

const root = workspace('authoring');
const pkg = resolve(process.argv[2] || 'target/stock-modules/distribution/Editor');
process.env.GAME_ENGINE_EDITOR_E2E_PACKAGE = pkg;
process.env.GAME_ENGINE_EDITOR_E2E_ROOT = root;
const {withEditor} = await import('../../apps/editor-e2e/desktop.mjs');
const sdk = join(pkg, 'release/gameplay');
assert.equal(digest(join(sdk, 'SDK.md')), digest('docs/game-app-developer/index.md'));
const template = name => join(sdk, 'templates', name + '.rs');
for (const name of ['blank', 'counter']) {
    assert.equal(digest(template(name)), digest('examples/project-gameplay/templates/' + name + '.rs'));
}

await withEditor('authoring', async ({view, pid}) => {
    await view.resize(1480, 950);
    const viewport = 'window.__TAURI_INTERNALS__.invoke("editor_viewport_editor_state")';
    const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
    const play = () => view.click('workspace-toolbar button', {label: 'Play'});
    const stop = async () => {
        await view.click('workspace-toolbar button', {label: 'Stop'});
        await view.waitFor(snapshot + '.then(s => s.mode === "edit" && !s.dirty)', 'clean Stop');
    };
    const waitStatus = expression => view.waitFor(viewport + '.then(s => s.game_status?.gameplay && (' +
        expression + ') && s.game_status)', expression);
    const monitor = 'document.querySelector("editor-gameplay-monitor")?.innerText';
    const create = async (name, choice) => {
        await view.waitFor('document.querySelector("svg.gameplay_counter")', 'starter choices');
        await view.click('button:has(svg.' + choice + ')');
        await view.fill('#project-name', name);
        await view.fill('#destination', root);
        await view.capture(join(root, name + '-setup.png'));
        await view.click('form button[type=submit]');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes(' +
            JSON.stringify(name) + ')', name);
        return join(root, name, 'assets/gameplay/main.rs');
    };
    const file = await create('Live Counter', 'gameplay_counter');
    assert.equal(digest(file), digest(template('counter')));
    const source = readFileSync(file, 'utf8');
    await play();
    const initial = await waitStatus('s.game_status.gameplay.score >= 1');
    const scope = await view.invoke('editor_authoring_scope');
    const inspect = () => view.invoke('editor_gameplay_inspect', {expectedGeneration: scope.workspace_generation});
    await view.waitFor(monitor + '?.includes("seconds")', 'live values');
    console.log('Live', pid, await inspect());
    writeFileSync(file, 'this will not compile');
    await view.waitFor(monitor + '?.includes("Reload failed")', 'compilation failure');
    const failed = await inspect();
    assert.equal(failed.run_id, initial.run_id);
    assert.equal(failed.reload_count, 0);
    await waitStatus('s.game_status.gameplay.score > ' + failed.values.seconds);
    await view.capture(join(root, 'diagnostic.png'));
    // Fix the error, then change a sibling independently. Both updates must preserve the run.
    const sibling = join(root, 'Live Counter/assets/gameplay/title.rs');
    writeFileSync(sibling, 'pub const NAME: &str = "Updated";');
    writeFileSync(file, source.replace('struct Counter;', 'mod title; struct Counter;').replace('"Counter"', 'title::NAME'));
    const applied = await waitStatus('s.game_status.gameplay.objective === "Updated"');
    assert.equal(applied.run_id, initial.run_id);
    assert.ok(applied.gameplay.score > failed.values.seconds);
    await view.waitFor(monitor + '?.includes("Changes applied")', 'reload success');
    const before = await inspect();
    writeFileSync(sibling, 'pub const NAME: &str = "Sibling";');
    const second = await waitStatus('s.game_status.gameplay.objective === "Sibling"');
    const after = await inspect();
    assert.equal(second.run_id, initial.run_id);
    assert.ok(after.reload_count > before.reload_count);
    assert.equal(after.reload_error, null);
    assert.ok(after.values.seconds >= before.values.seconds);
    console.log('Reload', after);
    await view.capture(join(root, 'live.png'));
    await stop();
    assert.deepEqual((await inspect()).values, {});

    // Use a regular project and add gameplay through the Game menu.
    const blank = await view.invoke('create_project', {name: 'New Rules', destination: root, template: 'blank'});
    const expectedRevision = (await view.invoke('editor_snapshot')).revision;
    await view.invoke('editor_open_project', {manifestPath: blank.manifestPath, expectedRevision, discardUnsaved: false});
    await view.evaluate('location.replace("/editor?adopt=1"); true');
    await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("New Rules")', 'blank scene');
    const wizard = async () => {
        await view.click('editor-header button.game-trigger');
        await view.click('#editor-game-menu button', {label: 'Project Gameplay…'});
        await view.waitFor('document.querySelector("editor-gameplay-wizard dialog[open]")', 'wizard');
    };
    await wizard();
    await view.capture(join(root, 'wizard.png'));
    await view.key('Escape', {code: 'Escape', windowsVirtualKeyCode: 27});
    await view.waitFor('!document.querySelector("editor-gameplay-wizard dialog[open]")', 'cancel');
    assert.ok(!(await view.invoke('editor_snapshot')).project.gameplay_module);
    await wizard();
    await view.click('editor-gameplay-wizard button', {label: 'Create Module'});
    await view.waitFor(snapshot + '.then(s => s.project.gameplay_module === "project")', 'module added');
    assert.equal(digest(join(root, 'New Rules/assets/gameplay/main.rs')), digest(template('blank')));
    await play();
    await waitStatus('s.game_status.gameplay.detail === "Ready"');
    await stop();
    console.log('Both starter paths passed', pid);
}, {openSample: false});
