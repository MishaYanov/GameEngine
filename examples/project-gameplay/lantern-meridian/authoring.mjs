// Exercise actual editor transactions in a disposable copy. No authored scene edits through the file system.
import assert from 'node:assert/strict';
import {withEditor} from '../../../apps/editor-e2e/desktop.mjs';
import {generate} from './generate.mjs';

await withEditor('lantern-authoring', async ({view, project}) => {
    await view.invoke('editor_open_project', {manifestPath: generate(project), expectedRevision: null, discardUnsaved: false});
    const before = await view.invoke('editor_snapshot');
    await view.invoke('editor_execute_incremental', {request: {
        expected_revision: before.revision, command: {type: 'select', keys: ['west-ward', 'east-ward']},
    }});
    await view.evaluate('location.replace("/editor"); true');
    await view.waitFor('document.querySelector("editor-workspace")', 'workspace');
    await view.resize(1480, 890);
    const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
    const size = before.document.entities.length;
    const generator = 'editor-path-generator';
    const open = async selector => {
        if (!await view.evaluate('!!document.querySelector(' + JSON.stringify(selector + ' > details[open]') + ')')) {
            await view.click(selector + ' > details > summary');
        }
    };
    try {
        await open('editor-path-inspector');
        await view.click('editor-path-inspector button', {label: 'Insert after 1'});
        await view.click('editor-path-inspector label', {label: 'Smooth spline (3+ points)'});
        await open(generator);
        await view.click(generator + ' button', {label: 'Create 6 new objects'});
        const generated = await view.waitFor(snapshot + '.then(s => !s.transaction && s.selection.length === 6 && s)',
            'committed generated obstacles');
        assert.equal(generated.document.entities.length, size + 6);
        const objects = state => state.document.entities.filter(item => generated.selection.includes(item.key));
        assert.ok(objects(generated).every(item => item.collider));
        await open('editor-path-inspector');
        await open(generator);
        await view.fill(generator + ' input[inputmode="decimal"]', '1.5');
        await view.click(generator + ' button', {label: 'Regenerate selection'});
        const changed = await view.waitFor(snapshot + '.then(s => !s.transaction && s.revision > ' +
            generated.revision + ' && s)', 'regenerated selection');
        assert.deepEqual(changed.selection, generated.selection);
        assert.notDeepEqual(objects(changed), objects(generated));
        await view.click('workspace-toolbar button', {label: 'Undo'});
        await view.waitFor(snapshot + '.then(s => s.revision > ' + changed.revision + ')', 'undo regeneration');
        assert.deepEqual(objects(await view.invoke('editor_snapshot')), objects(generated));
        await view.click('workspace-toolbar button', {label: 'Undo'});
        const restored = await view.waitFor(snapshot + '.then(s => s.document.entities.length === ' + size + ' && s)',
            'undo generation');
        assert.deepEqual(restored.document.entities, before.document.entities);
        console.log('Native obstacle generation, stable regeneration and undo passed.');
        for (const kind of ['trigger', 'landmark']) {
            await open('editor-path-inspector');
            await open(generator);
            await view.waitFor('document.querySelector("editor-path-generator select:enabled")', 'geometry selector');
            await view.evaluate(`(() => {
                const select = document.querySelector('editor-path-generator select');
                select.value = '${kind}';
                select.dispatchEvent(new Event('change', {bubbles: true}));
                return true;
            })()`);
            await view.click(generator + ' button', {label: 'Create 6 new objects'});
            const result = await view.waitFor(snapshot + '.then(s => !s.transaction && s.selection.length === 6 && s)',
                'generated ' + kind);
            const items = result.document.entities.filter(item => result.selection.includes(item.key));
            assert.equal(items.length, 6);
            assert.ok(items.every(item => kind === 'trigger' ? item.collider?.interaction?.sensor : !item.collider));
            await view.click('workspace-toolbar button', {label: 'Undo'});
            await view.waitFor(snapshot + '.then(s => s.document.entities.length === ' + size + ')', 'undo ' + kind);
            console.log('Native', kind, 'generation and undo passed.');
        }
    } catch (error) {
        console.error(await view.evaluate('document.querySelector("inspector-panel")?.innerText.slice(-900)'));
        throw error;
    }
}, {openSample: false});
