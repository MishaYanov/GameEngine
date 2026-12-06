import {signal} from '@angular/core';
import {TestBed} from '@angular/core/testing';
import {describe, expect, it, vi} from 'vitest';
import {EditorService} from '../../../../core/editor/editor.service';
import {DEFAULT_VIEWPORT_SETTINGS, type ViewportAction, type ViewportSettings} from '../../../../core/editor/viewport-editor.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {GameAcousticsComparison} from './game-acoustics-comparison';

function setup() {
    const run = signal<string | null>('run-1');
    const settings = signal<ViewportSettings>({...DEFAULT_VIEWPORT_SETTINGS, view: 'game'});
    const supported = signal(true);
    const attached = signal(true);
    const pending = signal(0);
    const generation = signal(1);
    const action = vi.fn(async (action: ViewportAction) => {
        if (action.type !== 'set_acoustics_bypass') throw new Error('Unexpected action');
        settings.update(value => ({...value, acoustics_bypass: action.enabled}));
    });
    TestBed.configureTestingModule({providers: [
        {provide: EditorService, useValue: {workspaceGeneration: generation, viewport: () => ({attached: attached()}),
            capabilities: () => supported() ? {commands: [{name: 'set_scene_acoustics'}]} : null}},
        {provide: ViewportEditorService, useValue: {gameStatus: () => run() ? {run_id: run()} : null, settings, pending, action}},
    ]});
    const fixture = TestBed.createComponent(GameAcousticsComparison);
    fixture.detectChanges();
    const root = fixture.nativeElement as HTMLElement;
    return {run, settings, supported, attached, pending, action, generation, fixture, root,
        button: () => root.querySelector<HTMLButtonElement>('button')};
}

describe('Game Play acoustics comparison', () => {
    it('sends the current native Play run and reflects the returned bypass state', async () => {
        const game = setup();
        expect(game.button()?.getAttribute('aria-pressed')).toBe('false');
        game.button()?.click();
        await game.fixture.whenStable();
        expect(game.action).toHaveBeenCalledExactlyOnceWith({type: 'set_acoustics_bypass', enabled: true, run_id: 'run-1'});
        expect(game.button()?.getAttribute('aria-pressed')).toBe('true');
        game.pending.set(1);
        game.fixture.detectChanges();
        expect(game.button()?.disabled).toBe(true);
        game.pending.set(0);
        game.run.set('run-2');
        game.settings.set({...DEFAULT_VIEWPORT_SETTINGS, view: 'game'});
        game.fixture.detectChanges();
        expect(game.button()?.getAttribute('aria-pressed')).toBe('false');
        game.button()?.click();
        await game.fixture.whenStable();
        expect(game.action).toHaveBeenLastCalledWith({type: 'set_acoustics_bypass', enabled: true, run_id: 'run-2'});
    });

    it('requires capability, native Game view and an attached live run', () => {
        const game = setup();
        game.supported.set(false);
        game.fixture.detectChanges();
        expect(game.button()).toBeNull();
        game.supported.set(true);
        game.attached.set(false);
        game.fixture.detectChanges();
        expect(game.button()).toBeNull();
        game.attached.set(true);
        game.settings.set(DEFAULT_VIEWPORT_SETTINGS);
        game.fixture.detectChanges();
        expect(game.button()).toBeNull();
        game.settings.set({...DEFAULT_VIEWPORT_SETTINGS, view: 'game'});
        game.run.set(null);
        game.fixture.detectChanges();
        expect(game.button()).toBeNull();
        expect(game.action).not.toHaveBeenCalled();
    });
});
