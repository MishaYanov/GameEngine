import assert from 'node:assert/strict';
import {writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import test from 'node:test';
import {packageDirectory, withEditor} from './desktop.mjs';

const desktop = process.platform === 'win32' && !!packageDirectory;
const composer = 'editor-agent-conversation #agent-question';
const answerSelector = '[aria-label="Agent answers"] article';
const projectTerm = 'velvetstarlightkey';

function assertScope(actual, expected) {
    assert.equal(actual.active_scene_id, expected.active_scene_id);
    assert.equal(actual.revision, expected.revision);
    assert.equal(actual.scene_revision, expected.scene_revision);
    assert.deepEqual(actual.selection, expected.selection);
}

test('Agent cites offline help and opted-in project notes and shows the captured selection', {
    skip: desktop ? false : 'Set GAME_ENGINE_EDITOR_E2E_PACKAGE and GAME_ENGINE_EDITOR_E2E_ROOT on Windows',
    timeout: 70_000,
}, () => withEditor('agent-context', async ({view, root, project}) => {
    await view.resize(1280, 820);
    const opened = await view.invoke('editor_snapshot');
    assert.deepEqual(opened.selection, []);
    const knight = opened.document.entities.find(entity => entity.name === 'Knight of the Oath');
    assert.ok(knight, 'The packaged Cinder Oath fixture has the Knight');

    await view.click('.workspace-primary button.ask-action');
    const badge = 'document.querySelector(' + JSON.stringify('[aria-label="Agent context"] .selection-label') +
        ')?.textContent.trim()';
    await view.waitFor(badge + ' === "Engine help"', 'the unselected Agent help context');
    const answerAt = index => 'document.querySelectorAll(' + JSON.stringify(answerSelector) + ')[' + index + ']';
    const textAt = (answer, selector) => answer + '?.querySelector(' + JSON.stringify(selector) + ')?.textContent.trim()';
    const ask = async question => {
        const index = await view.evaluate('document.querySelectorAll(' + JSON.stringify(answerSelector) + ').length');
        await view.fill(composer, question);
        await view.click('editor-agent-conversation button[type=submit]');
        const answer = answerAt(index);
        await view.waitFor(textAt(answer, 'h3') + ' === ' + JSON.stringify(question), 'the new Agent answer');
        return {answer, selector: answerSelector + ':nth-child(' + (index + 1) + ')'};
    };

    const help = await ask('Frame Selection renderable bounds');
    await view.waitFor(textAt(help.answer, '.top-reference blockquote'), 'a visible offline help excerpt');
    assert.match(await view.evaluate(textAt(help.answer, '.top-reference blockquote')), /frame selected renderable bounds/i);
    assert.match(await view.evaluate(textAt(help.answer, '.top-reference figcaption')), /Engine help/);
    assert.equal(await view.evaluate('!!' + help.answer + '?.querySelector(".observed")'), false);
    assert.equal(await view.evaluate(help.answer + '.querySelector(".answer-sources").open'), false);
    await view.click(help.selector + ' .answer-sources > summary');
    const helpSources = await view.evaluate('Array.from(' + help.answer + '.querySelectorAll(".answer-sources[open] .source-path"), item => item.textContent.trim())');
    assert.ok(helpSources.includes('viewport-implementation.md'), 'the framing excerpt cites the shipped viewport guide');
    assertScope(await view.invoke('editor_snapshot'), opened);

    const missing = await ask(projectTerm);
    await view.waitFor(textAt(missing.answer, '.answer-state') + '?.includes("No matching references.")', 'the honest no-evidence state');
    assert.equal(await view.evaluate('!!' + missing.answer + '?.querySelector(".answer-sources, .top-reference")'), false);
    assertScope(await view.invoke('editor_snapshot'), opened);

    const note = join(project, 'agent-knowledge.md');
    const noteText = 'Velvetstarlightkey opens the practice vault.';
    await writeFile(note, '# Practice vault key\n\n' + noteText + '\n', {flag: 'wx'});
    const projectHelp = await ask(projectTerm);
    await view.waitFor(textAt(projectHelp.answer, '.top-reference blockquote') + ' === ' + JSON.stringify(noteText), 'the newly opted-in project reference');
    assert.match(await view.evaluate(textAt(projectHelp.answer, '.top-reference figcaption')), /Project reference/);
    await view.click(projectHelp.selector + ' .answer-sources > summary');
    assert.equal(await view.evaluate(textAt(projectHelp.answer, '.answer-sources[open] .source-path')), 'agent-knowledge.md');
    assertScope(await view.invoke('editor_snapshot'), opened);

    await view.click('scene-entities-panel [role="treeitem"][data-key=' + JSON.stringify(knight.key) + ']');
    await view.waitFor(badge + '?.includes("Knight of the Oath")', 'the selected Knight context');
    const captured = await view.invoke('editor_snapshot');
    assert.deepEqual(captured.selection, [knight.key]);
    const selected = await ask('What components are available on this object in the Inspector?');
    await view.waitFor(textAt(selected.answer, 'details.observed summary') + '?.includes("Knight of the Oath")', 'the captured object details');
    await view.click(selected.selector + ' details.observed > summary');
    const transform = await view.evaluate('Array.from(' + selected.answer +
        '.querySelectorAll(\'details.observed[open] [aria-label="Captured local transform"] dd\'), item => item.textContent.trim())');
    assert.deepEqual(transform, ['0, 0.29, 0', '0, 180, 0', '1, 1, 1']);
    const components = await view.evaluate(textAt(selected.answer, '[aria-label="Captured components"]'));
    assert.match(components, /mesh renderer/i);
    assert.match(components, /animation/i);
    await view.waitFor(textAt(selected.answer, '.top-reference blockquote, .answer-state'), 'the selected question to finish');
    assertScope(await view.invoke('editor_snapshot'), captured);
    await view.capture(join(root, 'agent-context.png'));
}, {environment: {ENGINE_AGENT_OLLAMA_MODEL: ''}}));
