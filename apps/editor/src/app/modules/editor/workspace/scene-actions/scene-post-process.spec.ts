import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {vi} from 'vitest';
import type {EditorCommand} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {NEUTRAL_POST_PROCESS, POST_PROCESS_COMMAND} from '../../../../core/editor/post-process.models';
import {type SceneEnvironment, validSceneEnvironment} from '../../../../core/editor/sky.models';
import {SceneEditingService} from '../scene-editing.service';
import {SceneEnvironmentInspector} from './scene-environment-inspector';

const manual = {exposure: {mode: 'manual', compensation_ev: 0}} as const;
const profile = {...NEUTRAL_POST_PROCESS, saturation: 0.5};

async function setup(initial: SceneEnvironment = {lighting: manual}) {
    const scene = signal('valley');
    const revision = signal(7);
    const environment = signal(initial);
    const supported = signal(true);
    const intervene = vi.fn(() => {});
    const execute = vi.fn(async (command: EditorCommand) => {
        if (command.type === POST_PROCESS_COMMAND) {
            environment.update(value => ({...value, post_process: command.post_process}));
        } else if (command.type === 'set_scene_lighting') {
            environment.update(value => ({...value, lighting: command.lighting}));
        }
        revision.update(value => value + 1);
    });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {
            capabilities: () => ({commands: [{name: 'set_scene_lighting'}, ...(supported() ? [{name: POST_PROCESS_COMMAND}] : [])]}),
            workspaceGeneration: () => 4, execute,
            snapshot: () => ({
                active_scene_id: scene(), mode: 'edit', revision: revision() + 10, scene_revision: revision(),
                document: {environment: environment(), lights: []},
            }),
        }},
        {provide: SceneEditingService, useValue: {
            withCommittedEdit: async (commit: () => Promise<void>) => {
                intervene();
                await commit();
                return true;
            },
        }},
    ]});
    const fixture = TestBed.createComponent(SceneEnvironmentInspector);
    const root: HTMLElement = fixture.nativeElement;
    fixture.componentRef.setInput('editable', true);
    await fixture.whenStable();
    const button = (name: string) => [...root.querySelectorAll('button')].find(item => item.textContent.trim() === name)!;
    const field = (name: string) => [...root.querySelectorAll('label')].find(item =>
        item.firstChild?.textContent?.trim() === name)!.querySelector<HTMLInputElement | HTMLSelectElement>('input, select')!;
    const enter = async (name: string, value: string) => {
        const element = field(name);
        element.value = value;
        element.dispatchEvent(new Event('input', {bubbles: true}));
        if (element instanceof HTMLSelectElement) element.dispatchEvent(new Event('change', {bubbles: true}));
        await fixture.whenStable();
    };
    const click = async (name: string) => {
        button(name).click();
        await fixture.whenStable();
    };
    return {root, fixture, button, field, enter, click, execute, revision, environment, scene, supported, intervene};
}

describe('Scene post-processing', () => {
    it('validates native profiles, including inactive bloom thresholds on Legacy', () => {
        expect(validSceneEnvironment({post_process: null})).toBe(true);
        expect(validSceneEnvironment({post_process: {...NEUTRAL_POST_PROCESS, bloom_threshold: 16}})).toBe(true);
        expect(validSceneEnvironment({post_process: profile})).toBe(false);
        expect(validSceneEnvironment({lighting: manual, post_process: profile})).toBe(true);
        for (const invalid of [{saturation: -1}, {contrast: 2.01}, {tint: [1, 2]}, {tint: [1, 2, 3]}, {vignette: 1.1},
            {bloom_intensity: Infinity}, {bloom_threshold: 17}, {unknown: 1}]) {
            expect(validSceneEnvironment({lighting: manual, post_process: {...profile, ...invalid}})).toBe(false);
        }
    });

    it('requires applied HDR exposure, supports reset and follows authoritative undo', async () => {
        const p = await setup({});
        expect(p.root.textContent).toContain('Choose Manual or Adaptive');
        const apply = p.button('Apply Post-processing');
        expect(apply.disabled).toBe(true);
        await p.enter('Exposure mode', 'manual');
        expect(p.field('Saturation').closest('fieldset')?.disabled).toBe(true);
        await p.click('Apply Lighting');
        expect(p.field('Saturation').closest('fieldset')?.disabled).toBe(false);
        expect(apply.disabled).toBe(true);
        await p.enter('Saturation', '0.5');
        await p.click('Apply Post-processing');
        expect(p.execute).toHaveBeenLastCalledWith({type: POST_PROCESS_COMMAND, post_process: profile}, 4, 18);
        expect(apply.disabled).toBe(true);
        await p.enter('Exposure mode', 'legacy');
        expect(p.button('Apply Lighting').disabled).toBe(true);
        expect(p.root.textContent).toContain('Reset Post-processing');
        await p.click('Reset Post-processing');
        expect(Number(p.field('Saturation').value)).toBe(1);
        expect(p.execute).toHaveBeenCalledTimes(2);
        await p.click('Apply Post-processing');
        expect(p.execute).toHaveBeenLastCalledWith({type: POST_PROCESS_COMMAND, post_process: null}, 4, 19);
        expect(p.button('Apply Lighting').disabled).toBe(false);
        p.environment.update(current => ({...current, post_process: profile}));
        await p.fixture.whenStable();
        expect(Number(p.field('Saturation').value)).toBe(0.5);
        expect(apply.disabled).toBe(true);
        expect(p.execute).toHaveBeenCalledTimes(3);
    });

    it('rejects invalid numbers and applies all channels together at their limits', async () => {
        const p = await setup();
        for (const [name, invalid, accepted] of [
            ['Saturation', '2.01', '0'], ['Contrast', '-1', '2'], ['Red tint', 'bad', '2'], ['Green tint', '', '0'],
            ['Blue tint', 'Infinity', '1.5'], ['Vignette', '1.01', '1'], ['Bloom intensity', '3', '2'],
            ['Bloom threshold', '16.1', '16'],
        ]) {
            await p.enter(name, invalid);
            expect(p.button('Apply Post-processing').disabled).toBe(true);
            expect(p.field(name).getAttribute('aria-invalid')).toBe('true');
            await p.enter(name, accepted);
        }
        await p.click('Apply Post-processing');
        expect(p.execute).toHaveBeenCalledExactlyOnceWith({type: POST_PROCESS_COMMAND, post_process: {
            saturation: 0, contrast: 2, tint: [2, 0, 1.5], vignette: 1, bloom_intensity: 2, bloom_threshold: 16,
        }}, 4, 17);
    });

    it('retains a rejected draft, clears it on scene changes and honors host support', async () => {
        const p = await setup();
        await p.enter('Vignette', '0.3');
        p.intervene.mockImplementationOnce(() => p.revision.set(8));
        await p.click('Apply Post-processing');
        expect(p.execute).not.toHaveBeenCalled();
        expect(p.root.querySelector('[role="alert"]')?.textContent).toContain('scene changed');
        expect(Number(p.field('Vignette').value)).toBe(0.3);
        p.scene.set('another');
        await p.fixture.whenStable();
        expect(Number(p.field('Vignette').value)).toBe(0);
        p.supported.set(false);
        await p.fixture.whenStable();
        expect(p.root.textContent).not.toContain('Post-processing');
    });
});
