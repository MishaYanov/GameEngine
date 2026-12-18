import {signal} from '@angular/core';
import {ComponentFixture, TestBed} from '@angular/core/testing';
import {EditorService} from '../../../../core/editor/editor.service';
import {type UiDocument, type UiDocumentAsset, type UiDocumentRecord} from '../../../../core/editor/ui-document.models';
import {ContextMenuService} from '../../../../shared/components/context-menu/context-menu.service';
import {UiEditor} from './ui-editor';
import {UiEditorService} from './ui-editor.service';

const baseRecord: UiDocumentAsset = {id: 'ui-asset', path: 'game-hud.ui.json', fingerprint: 'original'};

function setup() {
    const workspaceGeneration = signal(3);
    const snapshot = signal({revision: 9, project_dirty: false, project: {game_hud: null, game_pause_ui: null},
        document: {entities: [{key: 'body', name: 'Player Body'}], bindings: {player: 'body'}}});
    const playing = signal(false);
    let stored: UiDocumentRecord | undefined;
    const scope = {workspaceGeneration: 3, nativeGeneration: 5, revision: 9};
    const saveUiDocument = vi.fn(async (_path: string, document: UiDocument) => {
        stored = {...baseRecord, fingerprint: 'saved', document};
        return stored;
    });
    const assignGameHud = vi.fn(async (id: string, slot: string) => {
        const old = snapshot();
        snapshot.set({...old, project_dirty: true, project: {...old.project, [slot === 'hud' ? 'game_hud' : 'game_pause_ui']: id}});
        return snapshot();
    });
    const saveProject = vi.fn(async () => snapshot.set({...snapshot(), project_dirty: false}));
    const previewUiDocument = vi.fn(async (document: UiDocument, width: number, height: number) =>
        document.widgets.map(widget => {
            const rect = [width / 2 - 5, height / 2 - 5, 10, 10];
            return {id: widget.id, rect, clip: rect};
        }));
    const openUiDocument = vi.fn(async () => stored);
    TestBed.configureTestingModule({
        imports: [UiEditor],
        providers: [
            UiEditorService,
            {provide: EditorService, useValue: {
                nativeAvailable: true, workspaceGeneration, playing, snapshot, catalogueFiles: signal([]),
                authoringScope: vi.fn(async () => scope), assets: vi.fn(async () => []),
                listUiDocuments: vi.fn(async () => []), openUiDocument, saveUiDocument, assignGameHud,
                previewUiDocument, saveProject,
            }},
        ],
    });
    const fixture = TestBed.createComponent(UiEditor);
    const workspace = TestBed.inject(UiEditorService);
    fixture.detectChanges();
    return {fixture, workspace, workspaceGeneration, playing, saveUiDocument, assignGameHud,
        previewUiDocument, openUiDocument, saveProject, scope};
}

function button(fixture: ComponentFixture<UiEditor>, text: string): HTMLButtonElement {
    const host = fixture.nativeElement as HTMLElement;
    const element = [...host.querySelectorAll('button')]
        .find(item => item.textContent.trim() === text || item.getAttribute('aria-label') === text);
    if (!element) throw new Error('Button is unavailable: ' + text);
    return element;
}

describe('Game UI Editor', () => {
    it('binds a gameplay key and resets the field when switching back to a scene source', async () => {
        const {fixture, workspace} = setup();
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('label');
        await fixture.whenStable();
        const host = fixture.nativeElement as HTMLElement;
        const source = host.querySelector<HTMLOptionElement>('option[value="gameplay"]')!.parentElement as HTMLSelectElement;
        source.value = 'gameplay';
        source.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        const key = host.querySelector<HTMLInputElement>('input[maxlength="64"]')!;
        key.value = 'score.total';
        key.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(workspace.selected()?.binding).toEqual({source: 'gameplay', field: 'value', target: 'score.total'});
        key.value = 'bad key';
        key.dispatchEvent(new Event('change'));
        expect(key.value).toBe('score.total');
        source.value = 'local_player';
        source.dispatchEvent(new Event('change'));
        await fixture.whenStable();
        expect(workspace.selected()?.binding).toMatchObject({source: 'local_player', field: 'grounded'});
    });

    it('creates a centered authored crosshair, requests native layout and assigns the saved document', async () => {
        const {fixture, workspace, previewUiDocument, saveUiDocument, assignGameHud, saveProject, scope} = setup();
        await fixture.whenStable();
        button(fixture, 'New UI Document').click();
        await fixture.whenStable();
        button(fixture, 'Add Crosshair').click();
        await fixture.whenStable();

        const widget = workspace.selected();
        expect(widget).toMatchObject({kind: 'crosshair', anchor: [0.5, 0.5], pivot: [0.5, 0.5],
            offset: [0, 0], size: [20, 20]});
        await vi.waitFor(() => expect(previewUiDocument).toHaveBeenCalledWith(workspace.document(), 960, 540));
        previewUiDocument.mockClear();
        workspace.updateWidget(widget!.id, {color: [1, 0.5, 0.5, 1]});
        await fixture.whenStable();
        expect(previewUiDocument).not.toHaveBeenCalled();

        button(fixture, 'Save UI Document').click();
        await fixture.whenStable();
        expect(saveUiDocument).toHaveBeenCalledWith('game-hud.ui.json', workspace.document(), null, scope);
        workspace.chooseSlot('pause');
        button(fixture, 'Assign to screen').click();
        await fixture.whenStable();
        expect(assignGameHud).toHaveBeenCalledWith('ui-asset', 'pause', scope);
        button(fixture, 'Save Project').click();
        await fixture.whenStable();
        expect(saveProject).toHaveBeenCalledOnce();
    });

    it('undoes and redoes a widget move with stable IDs and asks before discarding a draft', async () => {
        const {fixture, workspace} = setup();
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('panel');
        const panel = workspace.selected()!;
        workspace.add('progress_bar');
        const bar = workspace.selected()!;
        expect(bar.parent).toBe(panel.id);

        workspace.updateWidget(bar.id, {offset: [20, 15]});
        workspace.undo();
        expect(workspace.selected()?.offset).toEqual([0, 0]);
        workspace.redo();
        expect(workspace.selected()).toMatchObject({id: bar.id, offset: [20, 15]});
        const review = workspace.reviewNavigation();
        await workspace.settleNavigation('cancel');
        expect(await review).toBe(false);
        expect(workspace.dirty()).toBe(true);
        const discard = workspace.reviewNavigation();
        await workspace.settleNavigation('discard');
        expect(await discard).toBe(true);
        expect(workspace.document()?.widgets).toEqual([]);
    });

    it('shows offset during pointer movement, commits one undoable move, and cancels with Escape', async () => {
        const {fixture, workspace, previewUiDocument} = setup();
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('panel');
        const panel = workspace.selected()!;
        workspace.add('label');
        workspace.selection.set(panel.id);
        const host = fixture.nativeElement as HTMLElement;
        await vi.waitFor(() => expect(host.querySelector('.widget.label-widget')).toBeTruthy());
        const canvas = host.querySelector<HTMLElement>('.canvas')!;
        vi.spyOn(canvas, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 960, 540));
        const widget = host.querySelector<HTMLButtonElement>('.widget.panel')!;
        Object.defineProperties(widget, {
            setPointerCapture: {value: vi.fn()},
            hasPointerCapture: {value: vi.fn(() => true)},
            releasePointerCapture: {value: vi.fn()},
        });
        const fire = (type: string, x: number, y: number) =>
            widget.dispatchEvent(new PointerEvent(type, {
                bubbles: true, pointerId: 1, button: 0, clientX: x, clientY: y,
            }));
        const offset = () => ['X', 'Y'].map(axis =>
            host.querySelector<HTMLInputElement>('input[aria-label="Offset ' + axis + '"]')!.valueAsNumber);
        const left = () => host.querySelector<HTMLElement>('.widget.label-widget')!.style.left;
        const previous = left();
        previewUiDocument.mockClear();
        fire('pointerdown', 100, 100);
        fire('pointermove', 115, 94);
        fixture.detectChanges();

        expect(offset()).toEqual([30, -12]);
        expect(workspace.selected()?.offset).toEqual([0, 0]);
        expect(left()).not.toBe(previous);
        expect(previewUiDocument).not.toHaveBeenCalled();
        widget.dispatchEvent(new KeyboardEvent('keydown', {key: 'Escape', bubbles: true}));
        fixture.detectChanges();
        expect(offset()).toEqual([0, 0]);
        expect(left()).toBe(previous);

        fire('pointerdown', 100, 100);
        fire('pointermove', 105, 94);
        fire('pointermove', 110, 94);
        fire('pointerup', 115, 94);
        fixture.detectChanges();
        expect(workspace.selected()?.offset).toEqual([30, -12]);
        expect(offset()).toEqual([30, -12]);
        workspace.undo();
        expect(workspace.selected()?.offset).toEqual([0, 0]);
    });

    it('places a child relative to its panel and resets the offset for each position button', async () => {
        const {fixture, workspace} = setup();
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('panel');
        const parent = workspace.selected()!.id;
        workspace.add('label');
        for (const [label, point] of [
            ['Top', [0.5, 0]], ['Bottom', [0.5, 1]], ['Left', [0, 0.5]],
            ['Right', [1, 0.5]], ['Center', [0.5, 0.5]],
        ] as const) {
            workspace.updateWidget(workspace.selected()!.id, {offset: [33, 46]});
            fixture.detectChanges();
            button(fixture, label).click();
            expect(workspace.selected()).toMatchObject({parent, anchor: point, pivot: point, offset: [0, 0]});
        }
    });

    it('reorders siblings, right-click deletes the addressed widget and restores it with Undo', async () => {
        const {fixture, workspace} = setup();
        const context = TestBed.inject(ContextMenuService);
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('panel');
        const panel = workspace.selected()!;
        workspace.add('label');
        const front = workspace.selected()!;
        workspace.selection.set(panel.id);
        workspace.add('button');
        const back = workspace.selected()!;
        fixture.detectChanges();
        button(fixture, 'Send Backward').click();
        expect(workspace.hierarchy().map(row => row.widget.id)).toEqual([panel.id, back.id, front.id]);

        const row = fixture.nativeElement.querySelector('button[title="' + front.id + '"]') as HTMLButtonElement;
        row.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2, clientX: 20}));
        const action = context.request()?.items.find(item => item.id === 'widget.delete');
        expect(action?.kind).toBe('action');
        if (action?.kind === 'action') context.execute(action);
        expect(workspace.document()?.widgets.map(widget => widget.id)).toEqual([panel.id, back.id]);
        expect(workspace.selection()).toBe(back.id);
        workspace.undo();
        expect(workspace.hierarchy().map(item => item.widget.id)).toEqual([panel.id, back.id, front.id]);
    });

    it('drops an open draft on project replacement and blocks opening while Play owns the workspace', async () => {
        const {fixture, workspace, playing, workspaceGeneration, openUiDocument} = setup();
        await fixture.whenStable();
        await workspace.startNew();
        workspace.add('label');
        expect(workspace.dirty()).toBe(true);
        workspaceGeneration.set(4);
        await fixture.whenStable();
        expect(workspace.document()).toBeNull();
        expect(workspace.dirty()).toBe(false);
        playing.set(true);
        expect(await workspace.open('ui-asset')).toBe(false);
        expect(openUiDocument).not.toHaveBeenCalled();
    });
});
