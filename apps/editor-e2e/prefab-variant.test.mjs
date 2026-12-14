import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {mkdir, readFile} from 'node:fs/promises';
import {dirname, join} from 'node:path';
import test from 'node:test';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const basePath = 'variant-qualification-base.json';
const variantPath = 'variant-qualification-child.json';
const execute = promisify(execFile);

test('Prefab variant keeps structural overrides separate from its live base and exports', {
    skip: process.platform !== 'win32' || !packageDirectory ? 'Requires packaged Windows Editor' : false,
    timeout: 145_000,
}, async () => {
    let project;
    let variantAssetId;
    await withEditor('prefab-variant', async ({view, root}) => {
        await view.resize(1540, 900);
        await view.fill('#project-name', 'Variant Qualification');
        await view.fill('#destination', root);
        await view.click('app-project-setup button[type=submit]');
        project = join(root, 'Variant Qualification', 'project.json');
        await view.waitFor('document.querySelector("scene-entities-panel")', 'the Scene hierarchy');
        await view.click('scene-entities-panel button[aria-label="Create Object"]');
        await view.click('[role="menuitem"]', {label: 'Cube'});
        const scene = await view.waitFor(snapshot + '.then(s => s.selection.length === 1 && s)', 'a selected Cube');
        await view.openAssets();
        await view.click('editor-prefab-authoring button', {label: 'Create Prop from Selection…'});
        await view.fill('dialog[open] input[placeholder="prop.json"]', basePath);
        await view.click('dialog[open] button', {label: 'Create Prop Asset'});
        await view.click('editor-prefab-source-editor dialog[open] button', {label: 'Close'});
        const base = await view.invoke('editor_prefab_source_open', {
            path: basePath, expectedRevision: scene.revision,
        });
        await view.click(`editor-assets-panel li[title="${basePath}"] > button`);
        await view.click('editor-prefab-authoring button', {label: 'Create Prop Variant…'});
        await view.fill('dialog[open] input[placeholder="prop-variant.json"]', variantPath);
        await view.click('dialog[open] button', {label: 'Create Variant'});
        await view.waitFor(`!document.querySelector('dialog[open]') &&
            document.querySelector('editor-assets-panel li[title="${variantPath}"]')`, 'the new variant in Assets');

        const openVariant = () => view.invoke('editor_prefab_source_open', {
            path: variantPath, expectedRevision: scene.revision,
        });
        const draft = await openVariant();
        variantAssetId = draft.asset_id;
        assert.equal(draft.variant.base_asset_id, base.asset_id);
        const localKey = draft.prefab.entities[0].key;
        let edit = await editVariant(view, draft, {
            type: 'set_variant_override', target: {source_entity: localKey, property: {kind: 'name'}},
            value: {kind: 'name', value: 'Variant Cube'},
        });
        edit = await editVariant(view, edit, {type: 'variant_add_child', parent: localKey, name: 'Variant detail'});
        const localChild = edit.prefab.entities.find(entity => entity.name === 'Variant detail');
        assert.equal(localChild.parent, localKey);
        const collider = id => ({
            id, schema_version: 1, enabled: true,
            data: {kind: 'collider', collider: {kind: 'oriented_box', half_extents: [.5, .5, .5], offset: [0, 0, 0]}},
        });
        edit = await editVariant(view, edit, {
            type: 'variant_put_component', source_entity: localChild.key, component: collider('detail-collider'),
        });
        await view.invoke('editor_prop_draft_save', {draftId: draft.draft_id, expectedDraftRevision: edit.draft_revision});
        await view.invoke('editor_prefab_source_close', {draftId: draft.draft_id});
        const onDisk = JSON.parse(await readFile(join(dirname(project), 'assets', variantPath), 'utf8'));
        assert.equal(onDisk.base_asset_id, base.asset_id);
        assert.equal(onDisk.overrides.length, 1);
        assert.equal(onDisk.structure.added_entities[0].key, localChild.key);
        assert.equal(onDisk.structure.components[0].component_id, 'detail-collider');

        base.prefab.entities[0].transform.scale = [1.5, 1, 1];
        base.prefab.entities[0].components.push(collider('base-collider'));
        base.prefab.entities.push({...localChild, key: 'inherited-detail', name: 'Inherited detail', components: []});
        await view.invoke('editor_prefab_source_save', {
            draftId: base.draft_id, prefab: base.prefab, expectedRevision: scene.revision,
        });
        const baseFile = join(dirname(project), 'assets', basePath);
        const baseBytes = await readFile(baseFile);
        let refreshed = await openVariant();
        assert.deepEqual(refreshed.prefab.entities[0].transform.scale, [1.5, 1, 1]);
        assert.equal(refreshed.prefab.entities[0].name, 'Variant Cube');
        assert.ok(refreshed.prefab.entities.some(entity => entity.key === 'inherited-detail'));
        const removeChild = {type: 'variant_remove_subtree', source_entity: 'inherited-detail'};
        refreshed = await editVariant(view, refreshed, removeChild);
        assert.ok(!refreshed.prefab.entities.some(entity => entity.key === 'inherited-detail'));
        assert.equal(refreshed.variant.removed_children[0].name, 'Inherited detail');
        refreshed = await editVariant(view, refreshed, {type: 'variant_restore_subtree', source_entity: 'inherited-detail'});
        assert.ok(refreshed.prefab.entities.some(entity => entity.key === 'inherited-detail'));
        refreshed = await editVariant(view, refreshed, removeChild);
        refreshed = await editVariant(view, refreshed, {
            type: 'variant_remove_component', source_entity: localKey, component_id: 'base-collider',
        });
        assert.ok(!refreshed.prefab.entities[0].components.some(component => component.id === 'base-collider'));
        const savedDraft = await view.invoke('editor_prop_draft_save', {
            draftId: refreshed.draft_id, expectedDraftRevision: refreshed.draft_revision,
        });
        refreshed = savedDraft.draft;
        assert.deepEqual(await readFile(baseFile), baseBytes, 'variant structure never edits the base');
        const placed = await view.invoke('editor_instantiate_linked_prefab', {
            path: variantPath, draftId: refreshed.draft_id, position: [2, 0, 0],
            expectedRevision: scene.revision, bindings: {},
        });
        await view.invoke('editor_prefab_source_close', {draftId: refreshed.draft_id});
        await view.invoke('editor_prefab_source_close', {draftId: base.draft_id});
        const saved = await view.invoke('editor_save_all', {expectedRevision: placed.revision});
        assert.ok(!saved.dirty && !saved.project_dirty);
    }, {openSample: false});

    await withEditor('prefab-variant-reopen', async ({view, root}) => {
        await view.invoke('editor_open_project', {manifestPath: project, expectedRevision: null, discardUnsaved: false});
        await view.evaluate('location.replace("/editor"); true');
        const scene = await view.waitFor(snapshot + '.then(s => s.document.entities.some(e => e.linked_prefab) && s)',
            'the reopened linked variant');
        const link = scene.document.entities.find(e => e.linked_prefab).linked_prefab;
        assert.equal(link.source.source_id, variantAssetId);
        assert.equal(link.source.prefab.entities[0].name, 'Variant Cube');
        assert.deepEqual(link.source.prefab.entities[0].transform.scale, [1.5, 1, 1]);
        assert.ok(!link.source.prefab.entities.some(entity => entity.key === 'inherited-detail'));
        assert.ok(link.source.prefab.entities.some(entity => entity.name === 'Variant detail'));
        const destination = join(root, 'export');
        await mkdir(destination);
        const plan = await view.invoke('editor_prepare_project_build', {expectedRevision: scene.revision, destination});
        const installed = await view.invoke('editor_finish_project_build', {buildId: plan.build_id});
        const player = await execute(join(installed.path, 'game.exe'), ['--smoke-test'], {
            cwd: installed.path, timeout: 45_000, windowsHide: true, env: {
                ...process.env, APPDATA: join(root, 'appdata'), LOCALAPPDATA: join(root, 'local'),
                TEMP: join(root, 'temp'), TMP: join(root, 'temp'), ENGINE_LOG_DIR: join(root, 'logs'),
            },
        });
        assert.match(player.stdout, /GAME_STARTUP_SMOKE_OK mode=player/);
    }, {openSample: false});
});

async function editVariant(view, draft, edit) {
    return view.invoke('editor_prop_draft_edit', {
        draftId: draft.draft_id, expectedDraftRevision: draft.draft_revision, edit,
    });
}
