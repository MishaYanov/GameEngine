import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {cp, mkdir, readFile, writeFile} from 'node:fs/promises';
import {basename, join} from 'node:path';
import test from 'node:test';
import {fileURLToPath} from 'node:url';
import {packageDirectory, withEditor} from './desktop.mjs';

const fixture = fileURLToPath(new URL('../headless/tests/fixtures/conditional-authoring/', import.meta.url));
const wave = new URL('../../projects/cinder-oath/assets/audio/blade-hit.wav', import.meta.url);
const digest = bytes => createHash('sha256').update(bytes).digest('hex');
const desktop = {
    skip: process.platform === 'win32' && packageDirectory ? false : 'Set the Windows Editor package and output root',
    timeout: 120_000,
};

test('Conditional controller bindings and feedback mixes survive reopen and Player export', desktop, () =>
    withEditor('input-feedback', async ({view, root, project}) => {
        // The optional door prefab requires a native-examples script. The player scene uses only stock components.
        await cp(fixture, project, {recursive: true, filter: source => basename(source) !== 'prefabs'});
        const assets = join(project, 'assets');
        const catalogPath = join(assets, 'asset-catalog.json');
        const index = JSON.parse(await readFile(catalogPath));
        index.assets = index.assets.filter(asset => asset.kind !== 'prefab');
        await writeFile(catalogPath, JSON.stringify(index));
        const relativePath = 'audio/cue-gate.wav';
        const wav = await readFile(wave);
        await mkdir(join(assets, 'audio'));
        await writeFile(join(assets, relativePath), wav);
        const open = async expectedRevision => {
            await view.invoke('editor_open_project', {
                manifestPath: join(project, 'project.json'), expectedRevision, discardUnsaved: false,
            });
            const {workspace_generation, revision} = await view.invoke('editor_authoring_scope');
            return {expectedGeneration: workspace_generation, expectedRevision: revision};
        };
        const rejection = (command, args) => view.evaluate('window.__TAURI_INTERNALS__.invoke(' +
            JSON.stringify(command) + ',' + JSON.stringify(args) + ').then(() => null, String)');

        const scope = await open(null);
        const [asset] = await view.invoke('editor_list_input_actions', scope);
        const {map} = await view.invoke('editor_open_input_actions', {...scope, assetId: asset.id});
        assert.equal(map.schema_version, 1);
        assert.deepEqual(map.layouts.map(layout => layout.id), ['airborne', 'land']);
        const attack = map.layouts[0].overrides.find(override => override.action_id === 'attack');
        attack.bindings.find(binding => binding.kind === 'gamepad_button').button = 'y';
        const save = {...scope, destination: asset.path, capture: {id: asset.id, fingerprint: asset.fingerprint}, map};
        const mapPath = join(assets, asset.path);
        const before = await Promise.all([readFile(mapPath), readFile(catalogPath)]);
        assert.match(await rejection('editor_save_input_actions', {...save, map: {...map, schema_version: 2}}),
            /Unsupported Input Actions schema version/);
        assert.deepEqual(await Promise.all([readFile(mapPath), readFile(catalogPath)]), before);
        const saved = await view.invoke('editor_save_input_actions', save);
        const bytes = await readFile(mapPath);
        assert.deepEqual(JSON.parse(bytes), map);
        assert.equal(saved.asset.revision, asset.revision + 1);
        assert.equal(saved.asset.fingerprint, digest(bytes));
        assert.equal(saved.asset.bytes, bytes.length);

        const draft = await view.invoke('editor_feedback_cues_read');
        const cues = [{event: 'gate_opened', path: relativePath}];
        const mix = {bus_percent: {mechanisms: 75}, scene_bus_percent: {'conditional-lab': {mechanisms: 40}}};
        const applied = await view.invoke('editor_feedback_cues_apply', {
            workspaceGeneration: draft.workspace_generation, expectedDigest: draft.catalog_digest, cues, mix,
        });
        const cuePath = join(assets, 'audio/cues.json');
        const catalog = await readFile(cuePath);
        assert.equal(applied.catalog_digest, digest(catalog));
        assert.deepEqual(JSON.parse(catalog), {schema_version: 1, cues, ...mix});

        const reopened = await open(scope.expectedRevision);
        assert.deepEqual(await view.invoke('editor_open_input_actions', {...reopened, assetId: asset.id}), saved);
        const audio = await view.invoke('editor_feedback_cues_read');
        assert.deepEqual(audio, {...applied, workspace_generation: reopened.expectedGeneration});
        const preview = await view.invoke('editor_feedback_cue_preview', {
            workspaceGeneration: audio.workspace_generation, relativePath,
        });
        assert.deepEqual(Buffer.from(preview), wav);
        const destination = join(root, 'exports');
        await mkdir(destination);
        const build = await view.invoke('editor_prepare_project_build', {destination, expectedRevision: reopened.expectedRevision});
        const output = await view.invoke('editor_finish_project_build', {buildId: build.build_id});
        assert.equal(JSON.parse(await readFile(join(output.path, 'project.json'))).schema_version, 1);
        for (const [path, expected] of [[asset.path, bytes], ['audio/cues.json', catalog], [relativePath, wav]]) {
            assert.deepEqual(await readFile(join(output.path, 'assets', path)), expected, path);
        }

        const obsolete = JSON.stringify({schema_version: 2, cues, ...mix});
        await writeFile(cuePath, obsolete);
        try {
            assert.match(await rejection('editor_feedback_cues_read', {}), /Unsupported feedback cue catalog schema version/);
            assert.equal(await readFile(cuePath, 'utf8'), obsolete);
        } finally {
            await writeFile(cuePath, catalog);
        }
    }, {openSample: false}));
