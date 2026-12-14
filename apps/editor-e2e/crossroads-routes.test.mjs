import assert from 'node:assert/strict';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const skip = process.platform !== 'win32' || !packageDirectory;

test('Crossroads checks walk to supplies placed on opposite sides of the trail', {skip, timeout: 90_000},
    () => withEditor('expedition-detour', async ({view, root}) => {
        await view.resize(1440, 900);
        await view.click('app-project-setup-preview button:has(svg.crossroads)');
        await view.waitFor('document.querySelector("#project-template").value === "crossroads"', 'Crossroads template');
        await view.fill('#project-name', 'Detour');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type=submit]');
        await view.waitFor('document.querySelector("editor-workspace")', 'Detour workspace');

        const initial = await view.invoke('editor_snapshot');
        const edits = [['timber', 4.5], ['oil', -4.5]].map(([role, x]) => {
            const key = initial.document.bindings[role];
            const {transform} = initial.document.entities.find(entity => entity.key === key);
            const [, y, z] = transform.position;
            return {key, transform: {...transform, position: [x, y, z]}};
        });
        await view.invoke('editor_execute_incremental', {request: {
            expected_revision: initial.revision,
            command: {type: 'set_transforms', space: 'local', snap: false, edits},
        }});
        const edited = await view.invoke('editor_snapshot');
        assert.equal(edited.revision, initial.revision + 1);
        for (const edit of edits) {
            const actual = edited.document.entities.find(entity => entity.key === edit.key);
            assert.deepEqual(actual.transform.position, edit.transform.position);
        }
        // Refresh the frontend after issuing a direct host command, without saving the scene.
        await view.evaluate('location.reload(); true');
        await view.waitFor('document.querySelector("editor-workspace") && document.body.innerText.includes("Detour")', 'edited workspace');
        await view.click('button[aria-label="Agent"]');
        await view.click('editor-project-plan button.toggle');
        await view.click('editor-project-plan button:enabled', {label: 'Run gameplay checks'});
        const status = 'document.querySelector("editor-project-plan editor-gameplay-checks [role=status]")?.textContent';
        await view.waitFor('/passed|failed|error/.test(' + status + ')', 'detour result');
        const report = await view.evaluate('document.querySelector("editor-project-plan editor-gameplay-checks").innerText');
        assert.match(report, /Pass · Expedition/, report);
        assert.match(report, /restored the checkpoint/, report);
        const after = await view.invoke('editor_snapshot');
        assert.equal(after.mode, 'edit');
        assert.equal(after.revision, edited.revision);
        assert.deepEqual(after.document, edited.document);
    }, {openSample: false}));
