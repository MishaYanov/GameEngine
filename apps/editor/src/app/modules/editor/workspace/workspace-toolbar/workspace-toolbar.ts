import {ActionError} from '../../components/action-error/action-error';
import {afterNextRender, Component, computed, inject, Injector, input, output, signal} from '@angular/core';
import type {WorkspaceAction} from '../../../../core/editor/editor-actions';
import {editorShortcutLabel} from '../../../../core/editor/editor-keymap';
import {CommandBuilder} from '../../../../core/editor/editor.models';
import type {SaveFileReport} from '../../../../core/editor/document-persistence.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {WorkspaceViewKind} from '../../../../core/editor/workspace/workspace-view';
import {EditorIcon, type EditorIconName} from '../../../../shared/icons/editor-icon';
import {AnimatorWorkspaceService} from '../animator/animator-workspace.service';
import {AnimationWorkspaceService} from '../animation/animation-workspace.service';
import {ControlGraphWorkspaceService} from '../control-graph/control-graph-workspace.service';
import {PropWorkspaceService} from '../prop-workspace/prop-workspace.service';
import {SceneEditingService} from '../scene-editing.service';
import {UiEditorService} from '../ui-editor/ui-editor.service';
import {WorkspaceDraftReview, type WorkspaceDraftTarget} from '../workspace-draft-review';

interface ToolbarEdit {
    readonly action: WorkspaceAction;
    readonly label: string;
    readonly icon: EditorIconName;
    readonly keys?: string;
    readonly shortcut?: string;
    readonly empty?: string;
}

const SCENE_EDITS: readonly ToolbarEdit[] = [
    {
        action: 'save', label: 'Save Scene', icon: 'save', keys: 'Control+S Meta+S',
        shortcut: editorShortcutLabel('document.save'), empty: 'Current scene has no unsaved changes'
    },
    {action: 'saveAll', label: 'Save All', icon: 'saveAll', empty: 'All changes saved'},
    {
        action: 'undo', label: 'Undo', icon: 'undo', keys: 'Control+Z Meta+Z',
        shortcut: editorShortcutLabel('document.undo'), empty: 'History is at the oldest edit'
    },
    {
        action: 'redo', label: 'Redo', icon: 'redo', keys: 'Control+Y Meta+Y Control+Shift+Z Meta+Shift+Z',
        shortcut: 'Ctrl/Cmd + Y or Ctrl/Cmd + Shift + Z', empty: 'History is at the latest edit'
    },
];

const SELECTION_EDITS: readonly ToolbarEdit[] = [
    {
        action: 'duplicate', label: 'Duplicate', icon: 'copy', keys: 'Control+D Meta+D',
        shortcut: editorShortcutLabel('selection.duplicate'), empty: 'Select an object'
    },
    {action: 'deleteSelection', label: 'Delete', icon: 'trash', keys: 'Delete', empty: 'Select an object'},
];

@Component({
    selector: 'workspace-toolbar',
    imports: [ActionError, EditorIcon],
    templateUrl: './workspace-toolbar.html',
    styleUrl: './workspace-toolbar.scss',
})
export class WorkspaceToolbar {
    readonly opening = input(false);
    readonly sceneActionsVisible = input(true);
    readonly terrainStrokeActive = input(false);
    readonly paletteAvailable = input(false);
    readonly paletteRequested = output<void>();
    readonly viewSelected = output<WorkspaceViewKind>();

    protected readonly editGroups = [
        {label: 'Scene edits', actions: SCENE_EDITS},
        {label: 'Selected entities', actions: SELECTION_EDITS},
    ];
    protected readonly paletteTitle = `Commands (${editorShortcutLabel('palette.open')})`;
    protected readonly editorService = inject(EditorService);
    protected readonly sceneEditing = inject(SceneEditingService, {optional: true});
    private readonly animator = inject(AnimatorWorkspaceService, {optional: true});
    private readonly animation = inject(AnimationWorkspaceService, {optional: true});
    private readonly gameUi = inject(UiEditorService, {optional: true});
    private readonly controlsGraph = inject(ControlGraphWorkspaceService, {optional: true});
    private readonly props = inject(PropWorkspaceService, {optional: true});
    private readonly drafts = inject(WorkspaceDraftReview);
    private readonly injector = inject(Injector);
    readonly actionError = signal<string | null>(null);

    protected readonly saveNotice = signal<string | null>(null);
    protected readonly playAction = computed(() => this.editorService.playing() ? 'stop' : 'play');
    protected readonly unsaved = computed(() =>
        this.editorService.dirty() || this.sceneEditing?.hasChanges() === true || this.animator?.dirty() === true ||
        this.animation?.hasDirty() === true || this.gameUi?.dirty() === true || this.controlsGraph?.dirty() === true ||
        !!this.props?.dirtySourcePaths().length || this.drafts.hasSceneDrafts());
    private readonly sceneUnsaved = computed(() => {
        const snapshot = this.editorService.snapshot();
        return this.sceneEditing?.hasChanges() === true ||
            snapshot?.scenes.some(scene => scene.id === snapshot.active_scene_id && scene.dirty) === true ||
            this.drafts.hasSceneDrafts();
    });
    private readonly workspaceReport = signal<{generation: number; files: readonly SaveFileReport[]} | null>(null);
    protected readonly saveFiles = computed(() => {
        const report = this.workspaceReport();
        return report?.generation === this.editorService.workspaceGeneration() ? report.files : this.editorService.savedFiles();
    });
    private readonly saveIssues = computed(() =>
        this.saveFiles().filter(file => file.outcome !== 'written').length);
    protected readonly saveIssue = computed(() => this.saveIssues() > 0);
    protected readonly saveSummary = computed(() => {
        const issues = this.saveIssues();
        if (issues > 0) return issues === 1 ? '1 file needs attention' : `${issues} files need attention`;
        const count = this.saveFiles().length;
        return count === 1 ? '1 file saved' : `${count} files saved`;
    });
    protected readonly saveOutcomes = {
        written: 'Saved',
        conflict: 'Changed on disk',
        failed: 'Could not save',
        blocked: 'Waiting to save',
    } as const;
    protected readonly canEditScene = computed(() => {
        const snapshot = this.editorService.snapshot();
        return this.canRunAction() && snapshot?.mode === 'edit' &&
            (snapshot.transaction === null || this.sceneEditing?.ownsTransaction());
    });
    private readonly pendingAction = signal(false);
    protected readonly canRunAction = computed(() =>
        this.editorService.nativeAvailable &&
        !this.opening() &&
        !this.pendingAction() &&
        !this.drafts.pending() &&
        (!this.editorService.busy() || this.sceneEditing?.ready() === true),
    );

    protected dismissActionError(): void {
        this.sceneEditing?.dismissError(this.actionError());
        this.actionError.set(null);
    }

    protected async controlPlay(step: boolean): Promise<void> {
        const snapshot = this.editorService.snapshot();
        if (!snapshot || (step && !snapshot.paused) || !this.editorService.playing() || !this.canRunAction()) return;
        this.pendingAction.set(true);
        this.actionError.set(null);
        try {
            await this.editorService.execute(step ? {type: 'step_play'} : {type: 'set_paused', paused: !snapshot.paused},
                this.editorService.workspaceGeneration(), snapshot.revision);
        } catch (error) {
            this.actionError.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.pendingAction.set(false);
        }
    }

    dispatch(action: WorkspaceAction): boolean {
        if (!this.canPerform(action)) return false;
        void this.runAction(action);
        return true;
    }

    canPerform(action: WorkspaceAction): boolean {
        if (action === 'stop') return this.canRunAction() && this.editorService.playing();
        if (!this.canEditScene() || this.sceneEditing?.ready() === false) return false;
        if (!this.sceneActionsVisible() && action !== 'play' && action !== 'saveAll') return false;
        switch (action) {
            case 'save':
                return this.sceneUnsaved() && !this.terrainStrokeActive();
            case 'saveAll':
                return this.unsaved() && !this.terrainStrokeActive();
            case 'undo':
                return this.editorService.snapshot()?.can_undo === true || this.sceneEditing?.hasChanges() === true;
            case 'redo':
                return this.editorService.snapshot()?.can_redo === true;
            case 'selectAll':
                return !!this.editorService.document()?.entities.length;
            case 'duplicate':
            case 'deleteSelection':
                return this.editorService.selection().length > 0;
            case 'play':
                return true;
        }
    }

    protected editTitle(item: ToolbarEdit): string {
        const label = item.shortcut ? `${item.label} (${item.shortcut})` : item.label;
        if (this.terrainStrokeActive() && (item.action === 'save' || item.action === 'saveAll')) {
            return `${label} · Commit or cancel the terrain stroke first`;
        }
        if (!this.canEditScene() || this.sceneEditing?.ready() === false || this.canPerform(item.action)) return label;
        return item.empty ? `${label} · ${item.empty}` : label;
    }

    protected dismissSaveReport(playControl: HTMLButtonElement): void {
        this.workspaceReport.set(null);
        this.editorService.clearSaveReport();
        afterNextRender(() => playControl.focus(), {injector: this.injector});
    }

    private async saveWorkspace(target: WorkspaceDraftTarget): Promise<void> {
        const files: SaveFileReport[] = [];
        const current = () => this.drafts.current(target);
        const fail = (path: string, message: string): SaveFileReport => ({
            path, message, outcome: /changed on disk|changed after opening|conflict/i.test(message) ? 'conflict' : 'failed',
        });
        const saveDraft = async (path: string, save: () => Promise<boolean>, failure: () => string) => {
            try {
                const saved = await save();
                if (current()) files.push(saved ? {path, outcome: 'written', message: null} : fail(path, failure()));
            } catch (error) {
                files.push(fail(path, error instanceof Error ? error.message : String(error)));
            }
        };
        if (this.editorService.dirty()) {
            try {
                await this.editorService.saveAll();
                files.push(...this.editorService.savedFiles());
            } catch (error) {
                files.push(fail('Scene and project files', error instanceof Error ? error.message : String(error)));
            }
        }
        if (!current()) return;
        if (this.props?.dirtySourcePaths().length) files.push(...await this.props.saveDirtySources());
        const {animation, animator, gameUi, controlsGraph} = this;
        if (current() && animation?.hasDirty()) {
            await saveDraft(animation.draftPath() ?? 'Animation Clip', () => animation.saveDraft(),
                () => animation.saveError() ?? 'Review the Animation draft.');
        }
        if (current() && animator?.dirty()) {
            await saveDraft(animator.document()?.asset.path ?? 'Animator', () => animator.save(),
                () => animator.error() ?? 'Review the Animator draft.');
        }
        if (current() && gameUi?.dirty()) {
            const path = gameUi.asset()?.path ?? gameUi.path().trim();
            await saveDraft(path || 'UI Document', () => gameUi.save(),
                () => gameUi.error() ?? 'Review the UI Document and its .ui.json path.');
        }
        if (current() && controlsGraph?.dirty()) {
            const path = controlsGraph.asset()?.path ?? controlsGraph.destination();
            await saveDraft(path || 'Controls Graph', () => controlsGraph.save(),
                () => controlsGraph.error() ?? controlsGraph.issues()[0]?.message ??
                    'Review the Controls Graph and its .controls.json path.');
        }
        if (!current()) return;
        this.workspaceReport.set(files.length ? {generation: target.generation, files} : null);
        if (!files.length) this.saveNotice.set('Changes saved');
    }

    private async runAction(action: WorkspaceAction): Promise<void> {
        this.pendingAction.set(true);
        this.actionError.set(null);
        this.saveNotice.set(null);
        const playTarget = action === 'play' ? this.drafts.capture() : null;
        const saveTarget = action === 'save' || action === 'saveAll' ? this.drafts.capture() : null;
        try {
            if (saveTarget) {
                this.workspaceReport.set(null);
                if (this.editorService.savedFiles().length) this.editorService.clearSaveReport();
                await this.drafts.applySceneDrafts(saveTarget);
                if (!this.drafts.current(saveTarget)) return;
            }
            const executeAction = async () => {
                const snapshot = this.editorService.snapshot();
                if (action !== 'stop' && (snapshot?.mode !== 'edit' || snapshot.transaction !== null)) return;
                if (action === 'save' || action === 'saveAll') {
                    if (!saveTarget || !this.drafts.current(saveTarget)) return;
                    if (action === 'saveAll') await this.saveWorkspace(saveTarget);
                    else {
                        await this.editorService.save();
                        this.saveNotice.set('Scene saved');
                    }
                    return;
                }
                if (action === 'selectAll') {
                    const limit = this.editorService.capabilities()?.max_selection ?? 4096;
                    const keys = snapshot?.document.entities.slice(0, limit).map(entity => entity.key) ?? [];
                    await this.editorService.execute(CommandBuilder.select(keys));
                    return;
                }
                if (playTarget) {
                    if (!snapshot || this.opening() || !this.drafts.current(playTarget)) return;
                    await this.editorService.execute(CommandBuilder.play(), playTarget.generation, snapshot.revision);
                    if (this.drafts.current(playTarget)) this.viewSelected.emit('game-preview');
                    return;
                }
                await this.editorService.execute(CommandBuilder[action]());
                if (action === 'stop') this.viewSelected.emit('scene-viewport');
            };
            const dispatch = async () => {
                if (this.sceneEditing && action !== 'stop') {
                    const completed = await this.sceneEditing.withCommittedEdit(executeAction);
                    if (!completed) this.actionError.set(this.sceneEditing.error());
                } else await executeAction();
            };
            if (playTarget) await this.drafts.run(playTarget, dispatch);
            else await dispatch();
        } catch (error) {
            this.actionError.set(error instanceof Error ? error.message : String(error));
        } finally {
            this.pendingAction.set(false);
        }
    }
}
