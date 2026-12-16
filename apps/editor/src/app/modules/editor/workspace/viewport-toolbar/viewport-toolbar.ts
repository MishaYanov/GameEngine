import {ActionError} from '../../components/action-error/action-error';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {SceneIsolationStatus} from '../scene-entities-panel/scene-isolation-status';
import {ViewBookmarkControls} from './view-bookmarks';
import {ToolPalette} from './tool-palette';
import {ViewportPalettes} from './viewport-palettes';
import {groups} from './palette-layout';
import {directions} from './view-cube';
import {ViewAxes} from './view-axes';
import {Component, computed, inject, input, output, signal} from '@angular/core';
import {EDITOR_ACTIONS, VIEWPORT_TOOL_ACTION_IDS} from '../../../../core/editor/editor-actions';
import {editorShortcutHelp, editorShortcutLabel, NATIVE_SCENE_NAVIGATION} from '../../../../core/editor/editor-keymap';
import {EditorService} from '../../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import type {
    ViewportAction,
    ViewportOrientation,
    ViewportPivot,
    ViewportPlane,
    ViewportProjection,
    ViewportSpace
} from '../../../../core/editor/viewport-editor.models';
import {EditorIcon, type EditorIconName} from '../../../../shared/icons/editor-icon';
import {EditorTooltip} from '../../../../shared/components/tooltip/editor-tooltip';
import {SceneEditingService} from '../scene-editing.service';

const TOOL_ICONS = {
    hand: 'hand',
    move: 'move',
    rotate: 'rotate',
    scale: 'scale'
} as const satisfies Record<string, EditorIconName>;

@Component({
    selector: 'editor-viewport-toolbar',
    imports: [ActionError, ViewBookmarkControls, EditorIcon, EditorTooltip, ViewAxes, ToolPalette, SceneIsolationStatus],
    providers: [EditorComponentService, ViewportPalettes],
    templateUrl: './viewport-toolbar.html',
    styleUrl: './viewport-toolbar.scss',
})
export class ViewportToolbar {
    readonly opening = input(false);
    readonly maximized = input(false);
    readonly neighborPreviewAvailable = input(false);
    readonly measurementStatus = input<string | null>(null);
    readonly maximizeRequested = output<void>();
    protected readonly viewport = inject(ViewportEditorService);
    protected readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService);
    protected readonly settings = this.viewport.settings;
    protected readonly palettes = inject(ViewportPalettes);
    protected readonly groups = groups;
    protected readonly diagonals = directions.filter(item => !item.face);
    protected readonly help = signal(false);
    protected readonly optionsOpen = signal(false);
    protected readonly shadingLabel = computed(() => {
        switch (this.settings().shading) {
            case 'lit':
                return 'Lit';
            case 'unlit':
                return 'Unlit';
            case 'normals': return 'Normals';
            case 'slope': return 'Slope ' + (this.settings().slope_limit_degrees ?? 45) + '°';
            case 'lighting': return 'Lighting';
            case 'complexity': return 'Triangles';
            case 'overdraw': return 'Overdraw';
            case 'wireframe':
                return 'Wireframe';
        }
    });
    protected readonly available = computed(() => this.viewport.nativeAvailable && !!this.editor.snapshot() &&
        !this.opening() && this.settings().view === 'scene' && !this.viewport.authoringGesture());
    protected readonly authoringAvailable = computed(() => this.available() && !this.editor.playing());
    protected readonly displayAvailable = computed(() => this.available() && this.viewport.pending() === 0);
    protected readonly neighborPreview = computed(() => this.viewport.state()?.neighbor_preview ?? null);

    canPerform(action: ViewportAction): boolean {
        if (action.type === 'cancel') return this.viewport.authoringGesture();
        if (action.type === 'set_move_snap' || action.type === 'set_surface_snap') return this.authoringAvailable();
        return this.available() && (!this.shouldCommitEdit(action) || this.authoringAvailable());
    }
    protected readonly tools = VIEWPORT_TOOL_ACTION_IDS.map(id => ({
        ...EDITOR_ACTIONS[id],
        shortcut: editorShortcutLabel(id),
        icon: TOOL_ICONS[EDITOR_ACTIONS[id].command.tool]
    }));
    protected readonly frame = EDITOR_ACTIONS['scene.frame'].command;
    protected readonly zoomIn = EDITOR_ACTIONS['scene.zoom-in'].command;
    protected readonly zoomOut = EDITOR_ACTIONS['scene.zoom-out'].command;
    protected readonly frameKey = editorShortcutLabel('scene.frame');
    protected readonly cancelKey = editorShortcutLabel('scene.cancel');
    protected readonly shortcuts = [...NATIVE_SCENE_NAVIGATION, ...editorShortcutHelp('scene')];
    protected readonly views: readonly {value: ViewportOrientation; label: string}[] = [
        {value: 'free', label: 'Free'}, {value: 'top', label: 'Top'}, {value: 'bottom', label: 'Bottom'},
        {value: 'front', label: 'Front'}, {value: 'back', label: 'Back'}, {value: 'left', label: 'Left'}, {value: 'right', label: 'Right'},
    ];

    dispatch(action: ViewportAction): boolean {
        if (!this.canPerform(action)) return false;
        void this.execute(action, this.shouldCommitEdit(action));
        return true;
    }

    protected toggleNeighbors(): void {
        this.dispatch({type: 'set_neighbor_preview', enabled: !this.neighborPreview()?.enabled});
    }

    protected space(value: string): void {
        if (value === 'world' || value === 'local') this.dispatch({type: 'set_space', space: value as ViewportSpace});
    }

    protected pivot(value: string): void {
        if (value === 'pivot' || value === 'center') this.dispatch({type: 'set_pivot', pivot: value as ViewportPivot});
    }

    protected plane(value: string): void {
        if (value === 'xz' || value === 'xy' || value === 'yz') this.dispatch({
            type: 'set_plane',
            plane: value as ViewportPlane
        });
    }

    protected projection(value: string): void {
        if (value === 'perspective' || value === 'orthographic') this.dispatch({
            type: 'set_projection',
            projection: value as ViewportProjection
        });
    }

    protected setSlope(input: HTMLInputElement): void {
        const degrees = input.valueAsNumber;
        input.value = String(this.settings().slope_limit_degrees ?? 45);
        if (this.displayAvailable() && Number.isInteger(degrees) && degrees >= 0 && degrees <= 89) {
            this.dispatch({type: 'set_slope_limit', degrees});
        }
    }

    protected setShading(select: HTMLSelectElement): void {
        const shading = select.value;
        select.value = this.settings().shading;
        if (this.displayAvailable() && (shading === 'lit' || shading === 'unlit' || shading === 'wireframe' ||
            shading === 'normals' || shading === 'slope' || shading === 'lighting' || shading === 'complexity' || shading === 'overdraw')) {
            this.dispatch({type: 'set_shading', shading});
        }
    }

    protected toggleVertices(): void {
        if (this.displayAvailable()) {
            this.dispatch({type: 'set_show_vertices', visible: !this.settings().show_vertices});
        }
    }

    protected orient(value: string): void {
        const diagonal = this.diagonals.find(item => item.key === value);
        if (diagonal) this.dispatch(diagonal.action);
        else if (this.views.some(view => view.value === value)) this.dispatch({
            type: 'orient',
            orientation: value as ViewportOrientation
        });
    }

    protected gridSpacing(input: HTMLInputElement): void {
        if (Number.isFinite(input.valueAsNumber) && input.valueAsNumber > 0) this.dispatch({
            type: 'set_grid_spacing',
            spacing: input.valueAsNumber
        });
        else input.value = String(this.settings().grid_spacing);
    }

    protected moveIncrement(input: HTMLInputElement): void {
        const translation = input.valueAsNumber;
        if (Number.isFinite(translation) && translation >= 0.0001 && translation <= 1_000_000) {
            if (this.dispatch({type: 'set_move_snap', translation})) return;
        }
        input.value = String(this.settings().move_snap);
    }

    protected activeIncrement(input: HTMLInputElement): void {
        const settings = this.settings();
        const rotate = settings.tool === 'rotate';
        const value = input.valueAsNumber;
        if (Number.isFinite(value) && value >= 0.0001 && this.dispatch({
            type: 'set_snap_increments',
            translation: settings.move_snap,
            rotation_degrees: rotate ? value : settings.rotation_snap_degrees,
            scale: rotate ? settings.scale_snap : value,
        })) return;
        input.value = String(rotate ? settings.rotation_snap_degrees : settings.scale_snap);
    }

    protected snapIncrements(rotate: HTMLInputElement, scale: HTMLInputElement): void {
        const values = [rotate.valueAsNumber, scale.valueAsNumber];
        if (values.every(value => Number.isFinite(value) && value > 0)) {
            this.dispatch({
                type: 'set_snap_increments',
                translation: this.settings().move_snap,
                rotation_degrees: values[0],
                scale: values[1]
            });
        } else {
            rotate.value = String(this.settings().rotation_snap_degrees);
            scale.value = String(this.settings().scale_snap);
        }
    }

    private shouldCommitEdit(action: ViewportAction): boolean {
        if (action.type === 'set_tool' && action.tool === 'hand' && this.editor.playing()) return false;
        return action.type === 'set_tool' || action.type === 'set_space' || action.type === 'set_pivot';
    }

    private async execute(action: ViewportAction, settleEdit: boolean): Promise<void> {
        try {
            if (settleEdit) await this.editing.withCommittedEdit(async () => {
                await this.viewport.action(action);
            });
            else await this.viewport.action(action);
        } catch {/* The viewport service owns user-visible errors. */
        }
    }
}
