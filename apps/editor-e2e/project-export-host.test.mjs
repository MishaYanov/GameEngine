import assert from 'node:assert/strict';
import {execFile} from 'node:child_process';
import {cp, mkdir, readFile, stat, writeFile} from 'node:fs/promises';
import {join, resolve} from 'node:path';
import test from 'node:test';
import {setTimeout as delay} from 'node:timers/promises';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import {packageDirectory, withEditor} from './desktop.mjs';

const execute = promisify(execFile);
const picker = fileURLToPath(new URL('./native-project-picker.ps1', import.meta.url));
const snapshot = 'window.__TAURI_INTERNALS__.invoke("editor_snapshot")';
const projectMenu = 'button[popovertarget="editor-project-menu"]';
const reportName = 'export-fixture-host.tsv';
const markerName = 'export-fixture-checkpoint';

function comparablePath(path) {
    // The Editor verifies canonical Windows paths, which can include a verbatim
    // prefix when the test helper and native child report the same directory.
    return resolve(path.replace(/^\\\\\?\\UNC\\/i, '\\\\').replace(/^\\\\\?\\/, '')).toLowerCase();
}

function assertRun(record, packaged, local, roaming, previous) {
    assert.deepEqual(record.slice(0, 3).map(comparablePath), [packaged, local, roaming].map(comparablePath));
    assert.equal(record[3], previous);
}

const HOST_SOURCE = String.raw`
use std::{env, fs, io::Write, path::PathBuf};

fn main() {
    assert_eq!(env::args().skip(1).collect::<Vec<_>>(), ["--player"]);
    let folder = env::current_dir().unwrap();
    assert!(folder.join("project.json").is_file());
    assert_eq!(fs::read(folder.join("runtime/config.txt")).unwrap(), b"generic-host-fixture");
    let local = PathBuf::from(env::var_os("LOCALAPPDATA").unwrap());
    let roaming = PathBuf::from(env::var_os("APPDATA").unwrap());
    fs::create_dir_all(&local).unwrap();
    let checkpoint = local.join("export-fixture-checkpoint");
    let existing_checkpoint = checkpoint.exists();
    fs::write(&checkpoint, b"saved fixture progress").unwrap();
    let report = PathBuf::from(env::var_os("TEMP").unwrap()).join("export-fixture-host.tsv");
    let mut writer = fs::OpenOptions::new().create(true).append(true).open(report).unwrap();
    writeln!(writer, "{}\t{}\t{}\t{}", folder.display(), local.display(), roaming.display(), existing_checkpoint).unwrap();
    writer.sync_all().unwrap();
}
`;

async function reports(path, count) {
    const deadline = Date.now() + 20_000;
    while (Date.now() < deadline) {
        const content = await readFile(path, 'utf8').catch(error => {
            if (error.code === 'ENOENT') return '';
            throw error;
        });
        // Only accept complete records, including their terminated final line.
        const lines = content.split('\n').slice(0, -1).map(line => line.trimEnd().split('\t'));
        if (lines.length >= count) return lines;
        await delay(100);
    }
    throw new Error(`Expected ${count} completed fixture-host runs`);
}

async function waitForRemoval(path) {
    const deadline = Date.now() + 10_000;
    while (Date.now() < deadline) {
        try {
            await stat(path);
        } catch (error) {
            if (error.code === 'ENOENT') return;
            throw error;
        }
        await delay(100);
    }
    throw new Error(`The disposable playtest profile was not removed: ${path}`);
}

const onWindows = process.platform === 'win32' && !!packageDirectory;

test('Editor configures, exports and launches a project-owned native host with regular and fresh profiles', {
    skip: onWindows ? false : 'Set the Windows Editor package and isolated output path',
    timeout: 140_000,
}, () => withEditor('project-owned-export', async ({view, root, pid}) => {
    const projectName = 'Packaging Fixture';
    const project = join(root, projectName);
    const destination = join(root, 'exports');
    const packaged = join(destination, projectName);
    const report = join(root, 'temp', reportName);

    await view.resize(1440, 900);
    await view.fill('#project-name', projectName);
    await view.fill('#destination', root);
    await view.click('app-project-setup button[type="submit"]');
    await view.waitFor(snapshot + '.then(s => s.project.name === ' + JSON.stringify(projectName) + ')', 'the blank project');
    await view.waitFor('!!document.querySelector("workspace-toolbar")', 'the Editor workspace');

    await mkdir(join(project, 'bin'));
    await mkdir(join(project, 'config'));
    await mkdir(destination);
    const source = join(project, 'bin', 'fixture-host.rs');
    const executable = join(project, 'bin', 'fixture-host.exe');
    await writeFile(source, HOST_SOURCE);
    await writeFile(join(project, 'config', 'input.txt'), 'generic-host-fixture');
    await execute('rustc', ['--edition=2021', source, '-o', executable], {
        cwd: project, windowsHide: true, timeout: 30_000,
        env: {...process.env, TEMP: join(root, 'temp'), TMP: join(root, 'temp'), TMPDIR: join(root, 'temp')},
    });

    await view.click(projectMenu);
    await view.click('#editor-project-menu:popover-open button', {label: 'Game Export Settings…'});
    const settings = 'editor-project-export-settings dialog[open]';
    await view.waitFor(`!!document.querySelector(${JSON.stringify(settings + ' #export-host')})`, 'the export settings dialog');
    const choose = async (kind, selection) => execute(process.env.GAME_ENGINE_EDITOR_E2E_POWERSHELL || 'powershell.exe', ['-NoProfile', '-NonInteractive', '-STA', '-File', picker,
        '-EditorProcessId', String(pid), '-EditorExecutable', join(packageDirectory, 'game-engine-editor.exe'),
        '-Picker', kind, '-FixtureRoot', root, '-Selection', selection], {windowsHide: true, timeout: 20_000});
    await view.click(settings + ' button', {label: 'Browse…'});
    await choose('export-host', executable);
    await view.waitFor(`document.querySelector(${JSON.stringify(settings + ' #export-host')})?.value === 'bin/fixture-host.exe'`, 'selected project host');
    await view.click(settings + ' button', {label: 'Choose Runtime File…'});
    await choose('runtime-file', join(project, 'config', 'input.txt'));
    await view.waitFor(`document.querySelector(${JSON.stringify(settings + ' .runtime-file label:first-child input')})?.value === 'config/input.txt'`, 'selected runtime file');
    await view.fill(settings + ' .runtime-file label:nth-child(2) input', 'runtime/config.txt');
    await view.click(settings + ' button', {label: 'Apply'});
    await view.waitFor(snapshot + '.then(s => s.project.export?.host === "bin/fixture-host.exe" && s.dirty)',
        'revisioned project export settings');

    await view.click('workspace-toolbar button', {label: 'Save All'});
    const saved = await view.waitFor(snapshot + '.then(s => !s.dirty && s)', 'saved export settings');
    const manifest = JSON.parse(await readFile(join(project, 'project.json'), 'utf8'));
    assert.deepEqual(manifest.export, {
        host: 'bin/fixture-host.exe', runtime_files: [{source: 'config/input.txt', destination: 'runtime/config.txt'}],
    });
    await assert.rejects(stat(report), {code: 'ENOENT'});

    await view.click(projectMenu);
    await view.click('#editor-project-menu:popover-open .export-trigger');
    await choose('destination', destination);
    await view.waitFor('document.querySelector("editor-project-build .export-status")?.textContent.trim() === "Export ready"',
        'the completed project-owned export');
    assert.deepEqual(await readFile(join(packaged, 'game.exe')), await readFile(executable));
    assert.equal(await readFile(join(packaged, 'runtime', 'config.txt'), 'utf8'), 'generic-host-fixture');
    assert.equal((await view.invoke('editor_snapshot')).revision, saved.revision);
    await assert.rejects(stat(report), {code: 'ENOENT'});

    // Updating an authoring input does not change the already completed export.
    await writeFile(join(project, 'config', 'input.txt'), 'changed source input');
    const run = async label => {
        if (!await view.evaluate('!!document.querySelector("#editor-export-status:popover-open")')) {
            await view.click('editor-project-build .export-status');
        }
        await view.click('#editor-export-status:popover-open button', {label});
    };
    await run('Run Exported Game');
    let result = await reports(report, 1);
    assertRun(result[0], packaged, join(root, 'local'), join(root, 'appdata'), 'false');
    assert.equal(await readFile(join(root, 'local', markerName), 'utf8'), 'saved fixture progress');

    await run('Run Exported Game');
    result = await reports(report, 2);
    assertRun(result[1], packaged, join(root, 'local'), join(root, 'appdata'), 'true');

    await run('Fresh Playtest');
    result = await reports(report, 3);
    const [workingDirectory, freshProfile, freshRoaming, priorCheckpoint] = result[2];
    assert.equal(comparablePath(workingDirectory), comparablePath(packaged));
    assert.equal(comparablePath(freshProfile), comparablePath(freshRoaming));
    assert.equal(priorCheckpoint, 'false');
    assert.ok(comparablePath(freshProfile).startsWith(comparablePath(join(root, 'temp')) + '\\engine-playtest-'));
    await waitForRemoval(freshProfile);
    assert.equal(await readFile(join(root, 'local', markerName), 'utf8'), 'saved fixture progress');

    // A standalone copy uses only its own staged runtime inputs, even though
    // the source project and the original export are in different directories.
    const relocated = join(root, 'relocated-package');
    await cp(packaged, relocated, {recursive: true, force: false, errorOnExist: true});
    await execute(join(relocated, 'game.exe'), ['--player'], {
        cwd: relocated, windowsHide: true, timeout: 20_000,
        env: {...process.env, LOCALAPPDATA: join(root, 'local'), APPDATA: join(root, 'appdata'), TEMP: join(root, 'temp')},
    });
    result = await reports(report, 4);
    assertRun(result[3], relocated, join(root, 'local'), join(root, 'appdata'), 'true');

    await writeFile(join(packaged, 'runtime', 'config.txt'), 'tampered packaged data');
    await run('Run Exported Game');
    await view.waitFor('!!document.querySelector("#editor-export-status [role=alert]")', 'tampered export rejection');
    assert.equal((await reports(report, 4)).length, 4);
}, {openSample: false}));
