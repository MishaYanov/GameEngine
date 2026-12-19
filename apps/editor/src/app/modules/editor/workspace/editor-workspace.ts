import {ActionError} from '../components/action-error/action-error';
import {EditHistory} from './workbench-tools/edit-history';
import type {WorldStarter} from './world-builder/world-builder.models';
import {PerformancePanel} from './workbench-tools/performance-panel';
import {LockedInspectors} from './workbench-tools/locked-inspectors';
import {OrthographicViews} from './workbench-tools/orthographic-views';
import {DetachedPanels} from './detached-panels';
import {DrawerLayout} from '../../../shared/components/drawer/drawer-layout';
import {PanelDocking} from './panel-docking';
import {EditorFooter, sceneToolHint} from '../components/editor-footer/editor-footer';
import {
    afterNextRender,
    Component,
    computed,
    DestroyRef,
    DOCUMENT,
    effect, untracked,
    ElementRef,
    inject,
    Injector,
    input,
    linkedSignal,
    output,
    signal,
    viewChild
} from '@angular/core';
import {listen} from '@tauri-apps/api/event';
import {formatInspectorNumber} from '../../../core/editor/authoring-number';
import {EDITOR_ACTIONS, type EditorActionId} from '../../../core/editor/editor-actions';
import {
    allowsFolder,
    availableObjectMenuActions,
    OBJECT_MENU_GROUPS,
    type ObjectMenuAction,
    objectMenuEntry
} from '../../../core/editor/editor-object-menu';
import {resolveEditorShortcut} from '../../../core/editor/editor-keymap';
import type {WorkspaceViewKind} from '../../../core/editor/workspace/workspace-view';
import {Drawer} from '../../../shared/components/drawer/drawer';
import {EditorPane} from '../../../shared/components/pane/pane';
import {EditorIcon, type EditorIconName} from '../../../shared/icons/editor-icon';
import {EditorDialog} from '../../../shared/components/dialog/dialog';
import {ContextActionBuilder} from '../../../shared/actions/context-action';
import {ContextMenuBuilder, type ContextMenuItem} from '../../../shared/builder/context-menu-builder';
import {EditorContextMenuTrigger} from '../../../shared/components/context-menu/context-menu-trigger';
import {ContextMenuService} from '../../../shared/components/context-menu/context-menu.service';
import {EditorService} from "../../../core/editor/editor.service";
import {SceneViewport} from "./scene-viewport/scene-viewport";
import {WorkspaceViewService} from './scene-viewport/workspace-view.service';
import {WorkspaceTabs} from "./workspace-tabs/workspace-tabs";
import {AnimationWorkspace} from './animation/animation-workspace';
import {AnimatorWorkspace} from './animator/animator-workspace';
import {ControlGraphWorkspace} from './control-graph/control-graph-workspace';
import {ControlGraphWorkspaceService} from './control-graph/control-graph-workspace.service';
import {AnimatorAssets} from './animator/animator-assets.service';
import {AnimatorWorkspaceService} from './animator/animator-workspace.service';
import {AnimationWorkspaceService} from './animation/animation-workspace.service';
import {PropWorkspace} from './prop-workspace/prop-workspace';
import {PropWorkspaceService} from './prop-workspace/prop-workspace.service';
import {PropPreviewService} from './prop-workspace/prop-preview.service';
import type {HierarchyReparentRequest} from './scene-entities-panel/scene-entities-panel';
import {SceneEntitiesPanel} from "./scene-entities-panel/scene-entities-panel";
import {SceneIsolation} from './scene-entities-panel/scene-isolation-status';
import {InspectorPanel} from './inspector-panel/inspector-panel';
import {AgentDrawer} from './agent-drawer/agent-drawer';
import {GameBuilder} from './game-builder/game-builder';
import {ProjectStart, type GameProfile} from './game-builder/project-start';
import type {BuilderDraft, BuilderTool, Point} from './game-builder/game-builder.models';
import {WorldDrafts} from './world-builder/world-session';
import {AgentAnswerActions} from './agent-drawer/agent-answer-actions';
import {AgentDrawerService} from './agent-drawer/agent-drawer.service';
import {McpAccessSession} from './agent-drawer/mcp-access-session';
import {AgentSelectionContextService} from './agent-drawer/agent-selection-context';
import {AUTHORING_DRAWER_CONFIG, type RightDrawerMode} from './agent-drawer/authoring-drawer';
import {WorkspaceToolbar} from './workspace-toolbar/workspace-toolbar';
import {AssetsPanel} from './assets-panel/assets-panel';
import {PropAssetSelection} from './prefabs/prop-asset-selection';
import {sameHierarchyScene, type SceneEntitiesModel} from './scene-entities-panel/scene-entities.model';
import type {HierarchyFolderCommand} from './scene-entities-panel/hierarchy-folder-editor';
import {SceneEditingService} from './scene-editing.service';
import {UiEditor} from './ui-editor/ui-editor';
import {UiEditorService} from './ui-editor/ui-editor.service';
import {WorkspaceDraftReview} from './workspace-draft-review';
import {
    WORKSPACE_LAYOUT_SCOPE_PROVIDER,
    WORKSPACE_LAYOUTS,
    WorkspaceLayoutPreferences, type WorkspaceLayoutPreset
} from './workspace-layout-preferences';
import {EditorComponentService} from '../../../shared/services/editor-component.service';
import {ScopedPaneRequests} from './scoped-pane-request';
import {SceneActions} from './scene-actions/scene-actions';
import {EnvironmentPreview} from './environment-profiles/environment-preview';
import {PlaytestTools} from './playtest/playtest-tools';
import type {PlanRequest} from './agent-drawer/project-plan';
import {SceneFlow} from './scene-flow/scene-flow';
import {SceneSwitchService} from './scene-actions/scene-switch.service';
import {sceneSwitchProgress} from './scene-actions/scene-switch-progress';
import {ProjectBuild} from './project-build/project-build';
import {ProjectExportSettings} from './project-build/project-export-settings';
import {type SceneMenuItem, ViewportEditorService} from '../../../core/editor/viewport-editor.service';
import {ViewportAssetDragService} from './viewport-asset-drag.service';
import {ViewportToolbar} from './viewport-toolbar/viewport-toolbar';
import {TerrainTools} from './terrain/terrain-tools';
import {WaterTools} from './terrain/water-tools';
import {BiomeTools} from './terrain/biome-tools';
import {GameInputManager, type InputMapRequest} from './game-input/game-input-manager';
import {InputActionsCatalog} from './game-input/input-actions-catalog.service';
import {CameraSettings} from './game-settings/camera-settings';
import {PhysicsLayersDialog} from './physics-layers/physics-layers-dialog';
import {SceneLightsDialog} from './scene-lights/scene-lights-dialog';
import {ParticleDesigner} from './particle-designer/particle-designer';
import {AudioWorkspace} from './audio-source/audio-workspace';
import {GameAcousticsComparison} from './audio-source/game-acoustics-comparison';
import {ComponentWorkspaceSession} from './components/component-workspace-session';
import {BehaviorWorkspace} from './components/behavior-workspace';
import {ParticleDesignerSession} from './particle-designer/particle-designer-session';
import {SelectedCameraPreviewService} from './game-settings/selected-camera-preview.service';
import {RuntimeInspector} from './runtime-inspector/runtime-inspector';
import {
    CommandBuilder,
    type EditorCommand,
    type EditorSnapshot,
    type EntityKey,
    type FolderId,
    type PrimitiveKind,
    type SceneId,
    type Vec3,
    type ViewportInput
} from '../../../core/editor/editor.models';
import {type NavigationDirection, WorkspaceNavigation} from './workspace-navigation';
import type {SceneDependencyRequest} from '../../../core/editor/scene-verification.models';
import {ViewBookmarks} from './viewport-toolbar/view-bookmarks';
import {assetResults, objectResults, settings as searchableSettings} from './command-palette/workspace-search';
import {CommandPalette} from './command-palette/command-palette';
import {FindUsages} from './find-usages/find-usages';
import {collectSceneReferences, type SceneReference} from './find-usages/scene-references';
import {editorProblems} from './problems-panel/editor-problems';
import {type EditorProblem, type ProblemLocation, ProblemsPanel} from './problems-panel/problems-panel';
import {FirstPlayableGuide} from './first-playable/first-playable-guide';
import type {WorldRegionRetryRequest} from '../../../core/editor/viewport-editor.models';
import {WorldMap} from './world-map/world-map';
import type {FoliageReview, ProjectObjectHit} from '../../../core/editor/world-authoring.models';

interface SceneObjectPlacement {
    readonly workspace_generation: number;
    readonly revision: number;
    readonly scene_id: SceneId;
    readonly position: Vec3 | null;
}

interface SceneViewportContextMenu extends SceneObjectPlacement {
    readonly play_position?: Vec3 | null;
    readonly measurement_position?: Vec3 | null;
    readonly client_x: number;
    readonly client_y: number;
}

interface SceneMeasurement {
    readonly start: Vec3;
    readonly distance?: number;
}

function scenePoint(value: unknown): value is Vec3 {
    return Array.isArray(value) && value.length === 3 &&
        [...value].every(axis => typeof axis === 'number' && Number.isFinite(Math.fround(axis)));
}

@Component({
    selector: 'editor-workspace',
    providers: [
        SceneIsolation, ViewBookmarks,
        SceneEditingService, WorkspaceDraftReview, ScopedPaneRequests, ViewportEditorService, ViewportAssetDragService,
        WORKSPACE_LAYOUT_SCOPE_PROVIDER, WorkspaceLayoutPreferences, DrawerLayout, PanelDocking, EditorComponentService,
        SceneSwitchService, WorkspaceViewService, WorkspaceNavigation, PropAssetSelection, PropWorkspaceService, PropPreviewService, AnimationWorkspaceService,
        SelectedCameraPreviewService, InputActionsCatalog, ComponentWorkspaceSession, AgentSelectionContextService, AgentDrawerService, AgentAnswerActions, McpAccessSession,
        AnimatorAssets, AnimatorWorkspaceService, ControlGraphWorkspaceService, ParticleDesignerSession, UiEditorService,
    ],
    imports: [
        ActionError,
        EditHistory, PerformancePanel, LockedInspectors, OrthographicViews, GameBuilder,
        EditorFooter, Drawer, EditorPane, EditorIcon, SceneViewport, WorkspaceTabs, SceneEntitiesPanel, InspectorPanel, AgentDrawer,
        WorkspaceToolbar, AssetsPanel, SceneActions, SceneFlow, ProjectBuild, ProjectExportSettings, ViewportToolbar, TerrainTools, WaterTools, BiomeTools,
        EnvironmentPreview, PlaytestTools, GameInputManager,
        EditorContextMenuTrigger,
        CameraSettings, PhysicsLayersDialog, SceneLightsDialog, ParticleDesigner, RuntimeInspector, AudioWorkspace, GameAcousticsComparison, BehaviorWorkspace, WorldMap,
        CommandPalette, FindUsages, ProblemsPanel, FirstPlayableGuide, PropWorkspace, AnimationWorkspace, AnimatorWorkspace, ControlGraphWorkspace, EditorDialog, UiEditor,
    ],
    templateUrl: './editor-workspace.html',
    styleUrls: [
        './editor-workspace.scss',
        './editor-world-play-layout.scss',
        './workbench-layout.scss',
        './workbench-tools/tools-layout.scss',
        './editor-workspace-primary.scss',
        './animation/animation-workspace-layout.scss',
        './agent-drawer/right-drawer-layout.scss',
    ],
    host: {
        '(keydown)': 'handleEditorShortcut($event)',
        '(document:keydown)': 'handleUnfocusedShortcut($event)',
        '(document:click)': 'dismissAssetDrawer($event)',
        '(document:focusin)': 'dismissAssetDrawer($event)',
        'data-editor-shortcut-scope': 'workspace',
    },
})
export class EditorWorkspace {
    readonly opening = input(false);
    readonly canOpenProject = input(false);
    readonly openProjectRequested = output<void>();
    readonly settingsRequested = output<void>();

    protected readonly editorService = inject(EditorService);
    protected readonly sceneEditing = inject(SceneEditingService);
    protected readonly viewportEditor = inject(ViewportEditorService);
    protected readonly assetDrag = inject(ViewportAssetDragService);
    protected readonly workspaceView = inject(WorkspaceViewService);
    protected readonly panels = inject(DetachedPanels);
    protected readonly reverseRow = computed(() => this.layout.reversed() !== (this.layout.grouped() && this.layout.details()));
    protected dockAssets(value: string): void {
        const edge = this.docking.edges.find(side => side === value);
        if (edge) this.layout.dock('assets', edge);
    }

    protected readonly layout = inject(WorkspaceLayoutPreferences);
    protected readonly docking = inject(PanelDocking);
    protected readonly layoutPresets = WORKSPACE_LAYOUTS;
    protected readonly workbenchPanel = signal<'history' | 'performance' | 'inspectors' | null>(null);
    protected readonly lockedKeys = linkedSignal<string, readonly string[]>({
        source: () => this.sceneContext(), computation: () => [],
    });
    protected readonly quad = this.layout.fourViews;
    protected readonly lightingObjects = computed(() => this.editorService.document()?.entities.filter(item => item.light || item.sky) ?? []);
    protected openLightingSettings(): void { this.lights()?.show(); }
    protected readonly fourViews = computed(() => this.quad() && this.workspaceView.activeViewKind() === 'scene-viewport' &&
        !this.editorService.playing() && !this.previewingCamera() && !this.selectedCameraPreview.active());

    protected showWorkbenchTool(tool: 'history' | 'performance' | 'inspectors' | 'quad'): void {
        this.docking.maximized.set(null);
        if (tool === 'quad') {
            if (this.workspaceView.activeViewKind() === 'scene-viewport') this.layout.setFourViews(!this.quad());
            else void this.requestWorkspaceView('scene-viewport').then(ok => { if (ok) this.layout.setFourViews(true); });
        } else {
            if (tool === 'inspectors') this.lockSelection();
            this.workbenchPanel.set(tool);
        }
        this.document.getElementById('editor-workspace-docks')?.hidePopover?.();
    }

    protected lockSelection(): void {
        const keys = this.editorService.selection();
        if (keys.length === 1 && !this.lockedKeys().includes(keys[0])) this.lockedKeys.update(current => [...current,keys[0]]);
    }

    protected unlockInspector(key: string): void {
        this.lockedKeys.update(keys => keys.filter(item => item !== key));
    }

    protected async inspectLocked(key: string): Promise<void> {
        if (!await this.requestWorkspaceView('scene-viewport')) return;
        this.layout.show('details');
        this.maximizeScene.set(false);
        await this.requestRightDrawer('inspector');
        await this.selectHierarchyObject(key);
    }

    protected async restoreLayout(item?: Parameters<WorkspaceLayoutPreferences['restore']>[0]): Promise<void> {
        const preset = item?.preset ?? 'build';
        if (preset === 'animation' || this.layout.preset() === 'animation' || preset === 'level' || preset === 'lighting') {
            if (!await this.requestWorkspaceView(preset === 'animation' ? 'animation-workspace' : 'scene-viewport')) return;
        }
        this.docking.maximized.set(null);
        this.maximizeScene.set(false);
        this.workbenchPanel.set(null);
        if (item) this.layout.restore(item);
        else {
            this.panels.closeAll();
            this.layout.reset();
        }
    }

    protected async applyProfile(preset: WorkspaceLayoutPreset): Promise<void> {
        const view = preset === 'animation' ? 'animation-workspace' : 'scene-viewport';
        if ((preset === 'animation' || preset === 'level' || preset === 'lighting' || this.layout.preset() === 'animation') &&
            !await this.requestWorkspaceView(view)) return;
        this.docking.maximized.set(null);
        this.maximizeScene.set(false);
        this.workbenchPanel.set(null);
        this.layout.select(preset);
        if (preset === 'lighting' || preset === 'level') await this.requestRightDrawer('inspector');
    }
    protected readonly uiWorkspace = inject(UiEditorService);
    protected readonly propWorkspace = inject(PropWorkspaceService);
    protected readonly propPreview = inject(PropPreviewService);
    protected readonly animationPreview = inject(AnimationWorkspaceService);
    protected readonly animatorAssets = inject(AnimatorAssets);
    protected readonly animatorWorkspace = inject(AnimatorWorkspaceService);
    protected readonly controlsGraph = inject(ControlGraphWorkspaceService);
    private readonly particles = inject(ParticleDesignerSession);
    protected readonly componentWorkspace = inject(ComponentWorkspaceSession);
    private readonly draftReview = inject(WorkspaceDraftReview);
    private readonly paneRequests = inject(ScopedPaneRequests);
    protected readonly previewingCamera = computed(() => this.cameraSettings()?.previewing() ?? false);
    protected readonly selectedCameraPreview = inject(SelectedCameraPreviewService);
    protected readonly missingGameCamera = computed(() => {
        const document = this.editorService.document();
        return !!document?.entities.some(entity => !!entity.camera) &&
            !document.entities.some(entity => entity.key === document.default_game_camera && entity.camera?.enabled);
    });
    private readonly document = inject(DOCUMENT);
    private readonly injector = inject(Injector);
    private readonly destroyRef = inject(DestroyRef);
    private readonly contextMenu = inject(ContextMenuService);
    protected readonly workspaceActionBlocked = computed(() => this.opening() || this.sceneSwitch.pending());
    protected readonly hierarchyError = signal<string | null>(null);
    protected readonly hierarchyVisible = computed(() => this.layout.hierarchy() && !this.sceneMaximized() &&
        !this.workspaceView.animationView() && !this.workspaceView.animatorView() && !this.workspaceView.uiView());
    protected readonly inspectorError = computed(() => {
        const message = this.sceneEditing.error();
        return message === this.hierarchyError() || message === this.workspaceToolbar()?.actionError() ? null : message;
    });

    private readonly creatingObject = signal<string | null>(null);
    private readonly createdObject = signal<{ key: EntityKey; context: string; name: string } | null>(null);
    protected readonly hierarchyCreationStatus = computed(() => {
        const created = this.createdObject();
        if (created?.context !== this.sceneContext() || !this.editorService.selection().includes(created.key)) {
            return this.creatingObject();
        }
        return this.showingAuthoringDrawer() && this.rightDrawerView() === 'inspector'
            ? `Created ${created.name}. Edit it in the Inspector.`
            : `Created ${created.name}. Open Inspector to edit it.`;
    });
    readonly objectActionsEnabled = computed(() =>
        !this.workspaceActionBlocked() && this.sceneEditing.ready() && this.creatingObject() === null);
    readonly availableObjectActions = computed<readonly ObjectMenuAction[]>(() => {
        if (!this.editorService.nativeAvailable || this.editorService.snapshot()?.mode !== 'edit') return [];
        const capabilities = this.editorService.capabilities();
        const primitives = capabilities?.primitive_assets === true;
        return availableObjectMenuActions(new Set(capabilities?.commands?.map(command => command.name)), primitives);
    });
    protected readonly batchParentingEnabled = computed(() =>
        this.editorService.capabilities()?.commands?.some(command => command.name === 'reparent_objects') ?? false,
    );
    protected readonly hierarchyFoldersEnabled = computed(() => {
        const names = new Set(this.editorService.capabilities()?.commands?.map(command => command.name));
        return (['create_folder', 'rename_folder', 'move_folder', 'move_roots_to_folder', 'remove_folder'] as const)
            .every(name => names.has(name));
    });
    protected readonly sceneContext = computed(() => `${this.editorService.workspaceGeneration()}:${this.editorService.snapshot()?.active_scene_id ?? ''}`);
    protected readonly terrainTargetCell = linkedSignal({source: this.sceneContext, computation: (): SceneId | null => null});
    private readonly editRevision = computed(() => {
        const snapshot = this.editorService.snapshot();
        return snapshot?.mode === 'edit' ? snapshot.revision : null;
    });
    private readonly nativeViewportGeneration = computed(() => this.viewportEditor.state()?.workspace_generation ?? null);
    private readonly sceneMenuScope = computed(() => {
        const scene = this.sceneContext();
        const revision = this.editRevision();
        const generation = this.nativeViewportGeneration();
        return revision !== null && generation !== null && this.workspaceView.activeViewKind() === 'scene-viewport' &&
            !this.workspaceActionBlocked() && !this.previewingCamera() && !this.selectedCameraPreview.active()
            ? {scene, revision, generation} : null;
    });
    private readonly sceneMeasurement = linkedSignal({
        source: this.sceneMenuScope,
        computation: (): SceneMeasurement | null => null,
    });
    protected readonly sceneMeasurementStatus = computed(() => {
        const measurement = this.sceneMeasurement();
        if (!measurement) return null;
        return measurement.distance === undefined
            ? 'Right-click the end point and choose Measure to Here.'
            : `Distance ${formatInspectorNumber(measurement.distance)} scene units`;
    });
    protected readonly sceneLabel = computed(() => {
        const snapshot = this.editorService.snapshot();
        return snapshot?.scenes.find(scene => scene.id === snapshot.active_scene_id)?.asset_path.split('/').at(-1) ?? 'Scene';
    });
    protected readonly componentPaneActive = computed(() => this.workspaceView.audioView() || this.workspaceView.behaviorView());
    protected readonly showingViewport = computed(() =>
        this.workspaceView.uiView() || this.workspaceView.animatorView() || this.workspaceView.controlsGraphView() || this.componentPaneActive() ? false :
            this.workspaceView.worldView() ? this.editorService.playing() || this.worldPreview() :
        this.workspaceView.animationView() ? this.animationPreview.ready() :
        this.workspaceView.propView() ? this.propPreview.ready() :
            this.previewingCamera() || !this.workspaceView.gameView() || this.editorService.playing()
    );
    private readonly sceneSwitch = inject(SceneSwitchService);
    protected readonly canOpenWorldCell = this.sceneSwitch.canSwitch;
    protected readonly worldTerrainAvailable = computed(() => this.editorService.capabilities()?.component_types
        ?.some(component => component.kind === 'terrain_tile') === true);
    protected readonly cellOpenError = this.sceneSwitch.error;
    protected readonly worldRevealError = signal<string | null>(null);
    protected readonly activeRegion = computed(() => {
        const snapshot = this.editorService.snapshot();
        return snapshot?.project.world_regions?.some(region => region.scene === snapshot.active_scene_id) ?? false;
    });
    protected readonly hierarchySelecting = signal<EntityKey | null>(null);
    protected readonly sceneProgress = computed(() => {
        const switching = this.sceneSwitch.loading();
        if (!switching && this.workspaceView.worldView() && !this.editorService.playing()) return null;
        const accepted = this.sceneSwitch.lastSwitch();
        if (!switching && !accepted) return null;

        return sceneSwitchProgress({
            switching,
            accepted,
            snapshot: this.editorService.snapshot(),
            viewport: this.editorService.viewport(),
            generation: this.editorService.workspaceGeneration(),
            nativeGeneration: this.viewportEditor.state()?.workspace_generation,
            gameView: this.workspaceView.gameView(),
            opening: this.opening(),
        });
    });
    protected readonly worldRegionRetrying = signal(false);
    protected readonly worldPlayError = signal<string | null>(null);
    protected readonly startingWorldPlay = signal(false);
    private readonly worldMap = viewChild(WorldMap);
    private readonly terrainTools = viewChild(TerrainTools);
    protected readonly worldPreview = computed(() => this.worldMap()?.showingPreview() === true);
    protected readonly worldBuilding = computed(() => this.worldMap()?.building() === true);
    protected readonly worldSpawn = linkedSignal({source: this.sceneContext, computation: (): Point | null => null});
    private readonly worldDrafts = inject(WorldDrafts);
    protected readonly maximizeScene = signal(false);
    protected readonly sceneMaximized = computed(() => this.maximizeScene() &&
        this.workspaceView.activeViewKind() === 'scene-viewport' && !this.previewingCamera() &&
        !this.selectedCameraPreview.active() && this.showingViewport());
    private readonly layoutElement = viewChild<ElementRef<HTMLElement>>('workspaceLayout');
    private readonly sceneToolbar = viewChild(ViewportToolbar);
    private readonly sceneSurface = viewChild<unknown, ElementRef<HTMLElement>>('sceneSurface', {read: ElementRef});
    private readonly workspaceTabs = viewChild(WorkspaceTabs);
    private readonly workspaceToolbar = viewChild(WorkspaceToolbar);
    private readonly hierarchy = viewChild(SceneEntitiesPanel);
    private readonly isolation = inject(SceneIsolation);
    private readonly inspector = viewChild(InspectorPanel);
    private readonly authoringDrawer = viewChild<Drawer>('authoringDrawer');
    private readonly agentDrawer = viewChild(AgentDrawer);
    private readonly builder = viewChild(GameBuilder);
    private readonly projectStart = inject(ProjectStart);
    protected readonly plannedDraft = signal<BuilderDraft | 'animation' | null>(null);
    protected readonly initialProfile = signal<GameProfile | null>(null);
    protected readonly builderOpened = signal(false);
    private readonly runtimeInspector = viewChild(RuntimeInspector);
    protected readonly agentSession = inject(AgentDrawerService);
    protected readonly mcp = inject(McpAccessSession);
    protected readonly playObservationTarget = computed(() =>
        this.runtimeInspector()?.observationTarget() ?? this.editorService.selection()[0] ?? null);
    protected readonly playObservationRequested = signal(false);
    protected readonly playObservationPending = signal(false);
    private readonly propPanel = viewChild(PropWorkspace);
    protected readonly authoringDrawerConfig = AUTHORING_DRAWER_CONFIG;
    protected readonly rightDrawerMode = signal<RightDrawerMode>('inspector');
    protected readonly rightDrawerView = computed(() => this.editorService.playing() ?
        (this.workspaceView.gameView() ? 'runtime-inspector' : 'inspector') : this.rightDrawerMode());
    protected readonly sceneInspectorVisible = computed(() =>
        this.workspaceView.activeViewKind() === 'scene-viewport' || this.workspaceView.gameView());
    protected readonly showingAuthoringDrawer = computed(() =>
        this.layout.details() && !this.workspaceView.uiView() &&
        (this.rightDrawerView() === 'agent' || this.rightDrawerView() === 'builder' ||
            (this.rightDrawerView() === 'inspector' && this.sceneInspectorVisible())));
    protected readonly rightDrawerLabel = computed(() => this.rightDrawerView() === 'agent' ? 'Agent'
        : this.rightDrawerView() === 'builder' ? 'Game Builder' : 'Inspector');
    protected readonly rightDrawerSwitchDisabled = computed(() =>
        this.workspaceActionBlocked() || this.editorService.playing() ||
        !this.editorService.snapshot());
    private readonly cameraSettings = viewChild(CameraSettings);
    private readonly sceneActions = viewChild(SceneActions);
    private readonly sceneFlow = viewChild(SceneFlow);
    private readonly gameInput = viewChild(GameInputManager);
    private readonly physicsLayers = viewChild(PhysicsLayersDialog);
    private readonly lights = viewChild(SceneLightsDialog);
    private readonly assets = viewChild(AssetsPanel);
    private readonly bookmarks = inject(ViewBookmarks);
    private readonly navigation = inject(WorkspaceNavigation);
    private readonly navigationBlocked = computed(() => this.workspaceActionBlocked() || this.editorService.playing() ||
        !!this.viewportEditor.state()?.gesture);
    readonly canGoBack = computed(() => !this.navigationBlocked() && this.navigation.canGoBack());
    readonly canGoForward = computed(() => !this.navigationBlocked() && this.navigation.canGoForward());
    private readonly projectBuild = viewChild(ProjectBuild);
    private readonly projectExportSettings = viewChild(ProjectExportSettings);
    protected readonly paletteOpen = signal(false);
    protected readonly problemsOpen = signal(false);
    protected readonly problemsActive = signal(false);
    private readonly usage = signal<{ key: EntityKey; context: string } | null>(null);
    protected readonly usageTarget = computed(() => {
        const usage = this.usage();
        if (!usage || usage.context !== this.sceneContext()) return null;
        return this.editorService.document()?.entities.find(entity => entity.key === usage.key) ?? null;
    });
    protected readonly sceneReferences = computed(() => {
        if (!this.usageTarget() && !this.problemsActive()) return [];
        const document = this.editorService.document();
        return document ? collectSceneReferences(document) : [];
    });
    protected readonly problems = computed(() => editorProblems(
        this.sceneReferences(), this.projectBuild()?.exportFailure() ?? null,
    ));
    protected readonly canRevealReference = computed(() => !this.workspaceActionBlocked() && this.sceneEditing.ready());
    protected readonly canOpenPalette = computed(() => !!this.editorService.snapshot() &&
        !this.workspaceActionBlocked() && !this.viewportEditor.state()?.gesture && this.contextMenu.request() === null);
    protected readonly paletteDisabledReason = (id: EditorActionId): string => {
        if (this.workspaceActionBlocked()) return 'Wait for the current scene operation';
        if (this.editorService.playing() && id !== 'game.stop' && id !== 'workspace.find-asset' && id !== 'workspace.toggle-assets') return 'Stop Play to use this command';
        if (id === 'workspace.ask-agent' && this.workspaceView.uiView()) return 'Open the Scene or Prop workspace';
        if (id === 'game.stop') return 'Start Play first';
        if (id === 'document.save') return 'The active document has no unsaved changes';
        if (id === 'document.save-all') return 'No unsaved changes ready to save';
        if (id === 'document.undo' || id === 'document.redo') return 'No matching edit in history';
        if (id.startsWith('selection.')) return 'Requires a selection or an editable scene';
        const action = EDITOR_ACTIONS[id];
        if (action.target === 'viewport') return 'Open the Scene view';
        if (action.target === 'create') return 'Requires an editable scene and engine support';
        return 'Unavailable in the current workspace';
    };
    private hierarchySelection: Promise<void> | null = null;
    protected readonly sceneEntities = computed<SceneEntitiesModel>(() => {
        const snapshot = this.editorService.snapshot();

        return {
            projectOpen: snapshot !== null,
            entities: snapshot?.document.entities ?? [],
            organization: snapshot?.document.organization,
        };
    }, {
        equal: sameHierarchyScene,
    });
    private frameIntent = 0;

    protected readonly statusHint = computed(() => {
        const state = this.viewportEditor.state();
        if (this.workspaceView.gameView()) return this.workspaceView.gameKeyboardCaptured() ? 'Esc releases input' : 'Click Game to capture input';
        if (this.workspaceView.activeViewKind() !== 'scene-viewport') return 'Ctrl+Shift+P   Commands';
        return sceneToolHint(state, this.editorService.selection().length > 0, this.sceneMeasurementStatus());
    });

    protected dismissAssetDrawer(event?: Event): void {
        if (!this.layout.assets() || this.layout.assetsPinned() || this.panels.detached('assets') ||
            this.docking.maximized() || this.docking.dragging() || this.assetDrag.dragging()) return;
        if (event) {
            const target = event.target;
            if (!(target instanceof Element) || !target.closest('.workspace-main, workspace-tabs, workspace-toolbar') ||
                target.closest('dialog, [popover], [role="menu"], app-splitter, .pane-title')) return;
        }
        this.layout.dismissAssets();
    }

    protected toggleAssets(): void {
        if (this.workspaceView.animationView()) return;
        if (this.sceneMaximized()) this.layout.show('assets');
        else this.layout.toggle('assets');
        this.maximizeScene.set(false);
    }

    protected handleUnfocusedShortcut(event: KeyboardEvent): void {
        if (event.target === this.document.body) this.handleEditorShortcut(event);
    }

    protected restoreWorkspace(): void {
        this.docking.maximized.set(null);
        this.layoutElement()?.nativeElement.querySelector<HTMLButtonElement>('.layout-trigger')?.focus();
    }

    protected handleEditorShortcut(event: KeyboardEvent): void {
        if (this.workspaceActionBlocked()) return;
        const id = resolveEditorShortcut(event);
        if (this.workspaceView.propView() && !this.propWorkspace.confirmingClose()) {
            if (event.defaultPrevented) return;
            const closesProp = event.key === 'Escape' && event.target instanceof Element &&
                event.target.closest('[aria-label="Prop Workspace"]') !== null;
            if (closesProp || id && this.runPropAction(id)) {
                event.preventDefault();
                event.stopPropagation();
                if (closesProp) void this.closePropWorkspace();
                return;
            }
        }
        if (id === 'document.save' && (this.workspaceView.animationView() || this.workspaceView.animatorView())) {
            if (event.target instanceof HTMLElement && event.target.matches('input,select,textarea')) event.target.blur();
            this.saveActiveAnimationDocument();
            event.preventDefault();
            event.stopPropagation();
            return;
        }
        if (id && (id === 'palette.open' || id === 'workspace.toggle-assets' || id === 'document.save-all' ||
            this.workspaceView.activeViewKind() === 'scene-viewport') && this.dispatchEditorAction(id)) {
            event.preventDefault();
            event.stopPropagation();
        }
    }

    protected handleNativeShortcut(id: EditorActionId): void {
        if (this.workspaceActionBlocked()) return;
        if (this.workspaceView.propView()) {
            if (!this.propWorkspace.confirmingClose()) this.runPropAction(id);
            return;
        }
        if (id === 'document.save' && this.workspaceView.animationView()) {
            this.saveActiveAnimationDocument();
            return;
        }
        if (this.workspaceView.activeViewKind() !== 'scene-viewport') return;
        const state = this.viewportEditor.state();
        if (state?.settings.view === 'scene' && state.focused && state.gesture === null) this.dispatchEditorAction(id);
    }

    private saveActiveAnimationDocument(): void {
        if (this.workspaceView.animatorView()) {
            if (this.animatorWorkspace.dirty()) void this.animatorWorkspace.save();
        } else if (this.animationPreview.hasDirty()) {
            void this.animationPreview.saveDraft();
        }
    }

    private readonly pendingFrame = signal<{
        readonly intent: number;
        readonly context: string;
        readonly key?: EntityKey
    } | null>(null);

    protected readonly canOpenWorkspaceMenu = (event: Event): boolean => {
        if (!this.workspaceMenuAvailable() || !(event.target instanceof Element)) return false;
        if (event.target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), dialog'))
            return false;
        return event.type !== 'contextmenu' || !event.target.closest('scene-viewport');
    };
    private nativeSceneMenuPending = false;
    private readonly worldRegionRetryFailure = signal<{
        readonly runId: string;
        readonly message: string
    } | null>(null);
    protected readonly worldRegionRetryError = computed(() => {
        const failure = this.worldRegionRetryFailure();
        return failure && failure.runId === this.viewportEditor.state()?.region_streaming?.run_id ? failure.message : null;
    });

    private currentObjectPlacement(placement: SceneObjectPlacement): boolean {
        const snapshot = this.editorService.snapshot();
        const viewport = this.viewportEditor.state();
        return snapshot?.mode === 'edit' && snapshot.active_scene_id === placement.scene_id &&
            snapshot.revision === placement.revision && viewport?.workspace_generation === placement.workspace_generation;
    }

    protected readonly canAskAgent = computed(() =>
        this.editorService.nativeAvailable && !this.workspaceView.uiView() && !this.rightDrawerSwitchDisabled());

    protected openCreateMenu(trigger: HTMLButtonElement): void {
        if (!this.workspaceMenuAvailable()) return;
        if (this.contextMenu.request()?.owner === trigger) {
            this.contextMenu.close();
            return;
        }
        const bounds = trigger.getBoundingClientRect();
        const menu = this.workspaceContextMenu();
        const objects = menu.find(item => item.id === 'workspace.create-object');
        const scene = menu.find(item => item.id === 'scene.create');
        const items = [...(scene ? [scene] : []), ...(objects?.kind === 'submenu' ? objects.children : [])];
        this.contextMenu.open({
            owner: trigger, returnFocus: trigger, label: 'Create', x: bounds.left, y: bounds.bottom, items,
        });
    }

    protected createMenuOpen(trigger: HTMLButtonElement): boolean {
        return this.contextMenu.request()?.owner === trigger;
    }

    private readonly objectContextMenu = this.buildObjectContextMenu();

    private buildObjectContextMenu(): ContextMenuBuilder<{ scene: string; placement?: SceneObjectPlacement }> {
        return ContextMenuBuilder.create<{ scene: string; placement?: SceneObjectPlacement }>()
            .submenu('workspace.create-object', 'Create Object', submenu => {
                for (const [index, group] of OBJECT_MENU_GROUPS.entries()) {
                    if (index) submenu.separator();
                    for (const entry of group) {
                        submenu.action(ContextActionBuilder.create<{ scene: string; placement?: SceneObjectPlacement }>(
                            'workspace.' + entry.id, entry.label,
                        ).when(() => this.availableObjectActions().includes(entry.id))
                            .enabledWhen(({
                                              scene,
                                              placement
                                          }) => scene === this.sceneContext() && this.workspaceMenuAvailable(!!placement) &&
                                this.objectActionsEnabled() && (!placement || this.currentObjectPlacement(placement)))
                            .run(({placement}) => this.runObjectAction(entry.id, null, placement)).build());
                    }
                }
            }, 'plus');
    }

    protected readonly workspaceContextMenu = (placement?: SceneObjectPlacement): readonly ContextMenuItem[] => {
        const context = this.sceneContext();
        const toolbar = this.workspaceToolbar();
        const build = this.projectBuild();
        const run = (action: () => void | Promise<unknown>) => () => {
            if (context === this.sceneContext() && this.workspaceMenuAvailable()) return action();
        };
        const workspaceCommand = (id: 'document.save' | 'document.save-all' | 'document.undo' |
            'document.redo' | 'game.play' | 'game.stop', icon?: EditorIconName): ContextMenuItem => {
            const action = EDITOR_ACTIONS[id];
            return {
                kind: 'action', id, label: action.label, icon, destructive: false,
                disabled: toolbar?.canPerform(action.command) !== true,
                execute: run(() => {
                    this.dispatchEditorAction(id);
                }),
            };
        };
        const playing = this.editorService.playing();
        let buildLabel = 'Export Game…';
        if (playing) buildLabel = 'Export Game… (stop Play first)';
        else if (this.editorService.dirty() || this.sceneEditing.hasChanges())
            buildLabel = 'Export Game… (save changes first)';
        const markPoint: ContextMenuItem[] = placement?.position && this.canAskAgent()
            ? [{
                kind: 'action', id: 'workspace.mark-agent-point', label: 'Mark Point for Agent', icon: 'locate',
                destructive: false, disabled: false, execute: () => this.markScenePointForAgent(placement),
            }]
            : [];
        return [
            ...this.objectContextMenu.build({scene: context, placement}),
            ...markPoint,
            {
                kind: 'action', id: 'project.build', label: buildLabel, icon: 'build',
                destructive: false, disabled: build?.canExport() !== true,
                execute: run(() => build?.exportProject())
            },
            {
                kind: 'action', id: 'scene.create', label: 'New Scene…', icon: 'plus',
                destructive: false, disabled: !this.canCreateScene(), execute: run(() => {
                    this.openNewScene();
                })
            },
            {kind: 'separator', id: 'workspace-edit'},
            workspaceCommand('document.save', 'save'),
            workspaceCommand('document.save-all', 'save'),
            workspaceCommand('document.undo'),
            workspaceCommand('document.redo'),
            {kind: 'separator', id: 'workspace-play'},
            playing ? workspaceCommand('game.stop', 'stop') : workspaceCommand('game.play', 'play'),
            {
                kind: 'action', id: 'workspace.problems', label: 'Problems', icon: 'script',
                destructive: false, disabled: false, execute: run(() => this.openProblems())
            },
        ];
    };

    private workspaceMenuAvailable(nativeRelease = false): boolean {
        const gesture = this.viewportEditor.state()?.gesture;
        // A trusted right-release is emitted after Fly ends. Its status may
        // still be queued behind the context menu event in the WebView.
        return !!this.editorService.snapshot() && !this.workspaceActionBlocked() &&
            (!gesture || (nativeRelease && gesture === 'fly')) && !this.document.querySelector('dialog[open]');
    }

    protected openPalette(): boolean {
        if (!this.canOpenPalette() || this.document.querySelector('dialog[open]')) return false;
        this.paletteOpen.set(true);
        return true;
    }

    async openGameBuilder(): Promise<void> {
        if (this.rightDrawerSwitchDisabled()) return;
        this.document.getElementById('editor-workspace-docks')?.hidePopover?.();
        if (!this.sceneInspectorVisible() && !await this.requestWorkspaceView('scene-viewport')) return;
        this.builderOpened.set(true);
        if (await this.requestRightDrawer('builder')) this.terrainTools()?.close();
    }

    protected async followPlan(request: PlanRequest): Promise<void> {
        if (request.world) {
            await this.openWorldBuilder({starter: request.world});
            return;
        }
        const context = this.sceneContext();
        await this.openGameBuilder();
        if (this.rightDrawerMode() === 'builder' && this.sceneContext() === context) {
            this.plannedDraft.set(request.manual ?? request.setup);
        }
    }

    protected async openWorldBuilder(request: {sketch?: BuilderDraft; proposal?: boolean; starter?: WorldStarter}): Promise<void> {
        const context = this.sceneContext();
        if (!await this.requestWorkspaceView('world-map') || context !== this.sceneContext()) return;
        this.rightDrawerMode.set('inspector');
        const open = () => {
            if (context === this.sceneContext()) this.worldMap()?.showBuilder(request.sketch, request.proposal, request.starter);
        };
        if (this.worldMap()) open();
        else afterNextRender(open, {injector: this.injector});
    }

    protected async setupWorldPlayer(spawn: Point | null): Promise<void> {
        const context = this.sceneContext();
        await this.openGameBuilder();
        if (this.rightDrawerMode() === 'builder' && this.sceneContext() === context) this.worldSpawn.set(spawn);
    }

    protected readonly canOpenBuilderTool = (tool: BuilderTool): boolean => {
        if (this.rightDrawerSwitchDisabled()) return false;
        switch (tool) {
            case 'input': return this.canOpenControls();
            case 'terrain': return this.worldTerrainAvailable() && !!this.terrainTools() && !this.viewportEditor.state()?.terrain_brush;
            case 'lighting': case 'camera': case 'physics': case 'scene': case 'flow': return this.sceneEditing.ready();
            case 'play': return this.canRunPaletteCommand('game.play');
            case 'ui-workspace': return this.canOpenUiEditor();
            case 'animation-workspace': case 'animation-controller': case 'audio-workspace':
            case 'behavior-workspace': case 'controls-graph': case 'world-map':
                return this.workspaceView.availableViews().includes(tool);
            case 'create_sky': case 'create_audio_source': case 'browse_models': case 'browse_props':
                return this.objectActionsEnabled() && this.availableObjectActions().includes(tool);
            default: return true;
        }
    };

    protected async openBuilderTool(tool: BuilderTool): Promise<void> {
        if (!this.canOpenBuilderTool(tool)) return;
        switch (tool) {
            case 'input': this.openControls(); break;
            case 'terrain': this.terrainTools()?.show(); break;
            case 'lighting': this.openLightingSettings(); break;
            case 'camera': this.cameraSettings()?.show(); break;
            case 'physics': this.openPhysicsLayers(); break;
            case 'scene': this.openSceneInformation(); break;
            case 'flow': this.openSceneFlow(); break;
            case 'assets': await this.findAsset(); break;
            case 'inspector': await this.requestRightDrawer('inspector'); break;
            case 'ui-workspace': await this.openUiEditor(); break;
            case 'play': this.dispatchEditorAction('game.play'); break;
            case 'validate': this.openProblems(); break;
            case 'animation-workspace': case 'animation-controller': case 'audio-workspace':
            case 'behavior-workspace': case 'controls-graph': case 'world-map':
                await this.requestWorkspaceView(tool); break;
            default: await this.runObjectAction(tool);
        }
    }

    openSceneFlow(): boolean {
        return !this.document.querySelector('dialog[open]') && (this.sceneFlow()?.show() ?? false);
    }

    canCreateScene(): boolean {
        return !this.workspaceActionBlocked() && this.sceneActions()?.canCreateScene() === true;
    }

    openNewScene(): boolean {
        return this.canCreateScene() && !this.document.querySelector('dialog[open]') &&
            (this.sceneActions()?.showNewScene() ?? false);
    }

    openSceneInformation(): boolean {
        return this.sceneActions()?.show() ?? false;
    }

    canOpenControls(): boolean {
        return this.gameInput()?.available() === true;
    }

    protected canOpenInputActionsAsset(): boolean {
        return !this.workspaceActionBlocked() && this.gameInput()?.canOpenInputActionsAsset() === true;
    }

    protected openInputActionsAsset(request: InputMapRequest): void {
        if (!this.workspaceActionBlocked() && !this.document.querySelector('dialog[open]')) this.gameInput()?.show(request);
    }

    canOpenUiEditor(): boolean {
        return this.uiWorkspace.available() && !this.workspaceActionBlocked();
    }

    async openUiEditor(assetId?: string, folder?: string): Promise<void> {
        if (!this.canOpenUiEditor() || this.document.querySelector('dialog[open]')) return;
        const context = this.sceneContext();
        if (!await this.requestWorkspaceView('ui-workspace') || context !== this.sceneContext()) return;
        this.workspaceTabs()?.focusTab('ui-workspace');
        if (folder !== undefined) await this.uiWorkspace.startNew(folder);
        else if (assetId) await this.uiWorkspace.open(assetId);
        else {
            const hud = this.uiWorkspace.assignedId();
            if (hud && !this.uiWorkspace.document()) await this.uiWorkspace.open(hud);
        }
    }

    openControls(): void {
        if (!this.document.querySelector('dialog[open]')) this.gameInput()?.show();
    }

    openPhysicsLayers(): boolean {
        return this.physicsLayers()?.show() ?? false;
    }

    protected async requestWorkspaceView(view: WorkspaceViewKind, replayOrigin?: 'scene' | 'prop'): Promise<boolean> {
        this.paneRequests.invalidate();
        const context = this.sceneContext();
        if (this.workspaceView.uiView() && view !== 'ui-workspace' && !await this.uiWorkspace.reviewNavigation()) return false;
        if (this.workspaceView.animationView() && view !== 'animation-workspace' &&
            !await this.animationPreview.reviewNavigation()) return false;
        if (this.componentPaneActive() && view !== this.workspaceView.activeViewKind() &&
            !await this.componentWorkspace.reviewNavigation()) return false;
        if (context !== this.sceneContext() || !this.workspaceView.availableViews().includes(view)) return false;
        this.workspaceView.selectView(view, replayOrigin, replayOrigin === undefined);
        return this.workspaceView.activeViewKind() === view;
    }

    protected recordAssetFolder(visit: {
        readonly previous: string; readonly current: string; readonly direction?: NavigationDirection;
    }): void {
        this.navigation.record({kind: 'folder', path: visit.previous}, {
            kind: 'folder',
            path: visit.current
        }, visit.direction);
    }

    async navigateHistory(direction: NavigationDirection): Promise<void> {
        if (this.navigationBlocked() || this.contextMenu.request() || this.document.querySelector('dialog[open], :popover-open')) return;
        await this.navigation.step(direction, async location => {
            if (location.kind === 'folder') {
                if (this.workspaceView.animationView() || !this.assets()?.replayFolder(location.path, direction)) return 'unavailable';
                this.maximizeScene.set(false);
                this.layout.show('assets');
                return 'applied';
            }
            if (location.kind === 'scene') {
                const snapshot = this.editorService.snapshot();
                if (!snapshot || location.id === snapshot.active_scene_id ||
                    !snapshot.scenes.some(scene => scene.id === location.id)) return 'unavailable';
                return await this.sceneSwitch.request(location.id, false) ? 'applied' : 'cancelled';
            }
            const active = this.workspaceView.navigationLocation();
            if (!this.workspaceView.availableViews().includes(location.view) ||
                active.view === location.view && active.origin === location.origin) return 'unavailable';
            return await this.requestWorkspaceView(location.view, location.origin) ? 'applied' : 'cancelled';
        });
    }

    protected handleNativeNavigation(input: ViewportInput): void {
        if (input.kind === 'pointer_up') this.dismissAssetDrawer();
        if (input.kind === 'pointer_up' && (input.button === 'back' || input.button === 'forward')) {
            void this.navigateHistory(input.button);
        } else if (input.kind === 'key_down' && !input.repeat && !input.modifiers.control &&
            !input.modifiers.super_key && !input.modifiers.shift) {
            if (input.code === 'BrowserBack' || input.modifiers.alt && input.code === 'ArrowLeft') {
                void this.navigateHistory('back');
            } else if (input.code === 'BrowserForward' || input.modifiers.alt && input.code === 'ArrowRight') {
                void this.navigateHistory('forward');
            }
        }
    }

    protected async requestRightDrawer(mode: RightDrawerMode): Promise<boolean> {
        if (this.rightDrawerSwitchDisabled() || this.draftReview.pending()) return false;
        if (this.rightDrawerMode() === mode) {
            this.focusRightDrawer(mode);
            return true;
        }
        let opened = false;
        const view = this.workspaceView.activeViewKind();
        await this.draftReview.run(this.draftReview.capture(), async () => {
            if (this.workspaceActionBlocked() || this.editorService.playing() ||
                this.workspaceView.activeViewKind() !== view) return;
            this.rightDrawerMode.set(mode);
            this.focusRightDrawer(mode);
            opened = true;
        });
        return opened;
    }

    protected async openAgentForInspection(expectedKey?: EntityKey): Promise<void> {
        if (!this.canAskAgent() || !await this.requestRightDrawer('agent')) return;
        this.withAgentDrawer(drawer => {
            const current = this.editorService.selection();
            if (expectedKey === undefined || current.length === 1 && current[0] === expectedKey) {
                drawer.requestAboutSelection();
            }
        });
    }

    protected async openAgentForAsset(asset: {id: string; label: string; path: string}): Promise<void> {
        const context = this.sceneContext();
        if (this.workspaceView.uiView() && !await this.requestWorkspaceView('scene-viewport')) return;
        if (context !== this.sceneContext() || !this.canAskAgent() || !await this.requestRightDrawer('agent') ||
            context !== this.sceneContext()) return;
        this.withAgentDrawer(drawer => drawer.requestAboutAsset(asset));
    }

    constructor() {
        const lifetime = this.destroyRef;
        effect(() => {
            const request = this.projectStart.pending();
            if (!request || this.rightDrawerSwitchDisabled()) return;
            this.projectStart.pending.set(null);
            if (request.generation !== this.editorService.workspaceGeneration()) return;
            this.initialProfile.set(request.profile);
            untracked(() => void this.openGameBuilder());
        });
        lifetime.onDestroy(() => this.panels.closeAll());
        effect(() => {
            this.workspaceView.activeViewKind();
            this.editorService.playing();
            this.sceneMaximized();
            untracked(() => this.panels.closeAll());
        });
        effect(() => {
            this.workspaceView.activeViewKind();
            this.sceneMaximized();
            this.layout.hierarchy();
            this.layout.details();
            this.layout.assets();
            this.layout.assetEdge();
            this.docking.maximized.set(null);
        });
        let layoutObserver: ResizeObserver | undefined;
        afterNextRender(() => {
            const container = this.layoutElement()?.nativeElement.querySelector<HTMLElement>('.workspace-frame');
            if (!container || typeof ResizeObserver === 'undefined') return;
            layoutObserver = new ResizeObserver(([entry]) => {
                if (entry?.contentRect.width) this.layout.compact.set(entry.contentRect.width < 864);
            });
            layoutObserver.observe(container);
        });
        lifetime.onDestroy(() => layoutObserver?.disconnect());

        this.listenForViewportContextMenu();
        // A proposal remains tied to its original grant while either builder reviews it.
        effect(() => {
            if (!this.mcp.active()) return;
            const reviewing = this.rightDrawerView() === 'agent' || this.rightDrawerView() === 'builder'
                || this.workspaceView.worldView();
            if (this.editorService.playing() || !reviewing) untracked(() => void this.mcp.stop());
        });
        effect(() => {
            if (!this.sceneMenuScope()) this.sceneMeasurement.set(null);
        });
        effect(() => {
            if (!this.editorService.playing()) this.playObservationRequested.set(false);
        });
        inject(AgentSelectionContextService).setSceneSubject(() => this.inspector()?.subject() ?? null);
        inject(AgentAnswerActions).setReveal((key, componentId) => {
            const context = this.sceneContext();
            this.rightDrawerMode.set('inspector');
            this.layout.show('details');
            afterNextRender(() => {
                if (this.sceneContext() !== context || this.rightDrawerMode() !== 'inspector') return;
                if (this.workspaceView.propView() && this.propWorkspace.selectedObject()?.key === key) {
                    this.propPanel()?.focusInspector();
                } else if (this.sceneEditing.entity()?.key === key) {
                    this.inspector()?.revealReference(key, componentId);
                }
            }, {injector: this.injector});
        });
        this.draftReview.setReviewers([
            () => this.gameInput()?.canLeaveProject() ?? true,
            () => this.sceneFlow()?.canLeaveProject() ?? true,
            () => this.physicsLayers()?.canLeaveProject() ?? true,
            () => this.projectExportSettings()?.canLeaveProject() ?? true,
            () => this.lights()?.canLeaveProject() ?? true,
            () => this.particles.canLeaveProject(),
            () => this.animationPreview.reviewNavigation(),
            () => this.componentWorkspace.reviewNavigation(),
            () => this.reviewPropNavigation(),
            () => this.animatorWorkspace.reviewNavigation(),
            () => this.controlsGraph.reviewNavigation(),
            () => this.uiWorkspace.reviewNavigation(),
        ]);
        this.workspaceView.setAuthoringAvailability({
            prop: () => this.propWorkspace.document()?.scope.generation === this.editorService.workspaceGeneration(),
            animator: this.animatorAssets.supported,
            ui: this.uiWorkspace.available,
            controlsGraph: this.controlsGraph.supported,
            audio: () => this.componentWorkspace.available('audio-workspace'),
            behavior: () => this.componentWorkspace.available('behavior-workspace'),
        });
        let previousView = this.workspaceView.activeViewKind();
        effect(() => {
            const next = this.workspaceView.activeViewKind();
            const previous = previousView;
            previousView = next;
            if (previous === next) return;
            afterNextRender(() => {
                if (this.workspaceView.activeViewKind() === next && this.document.activeElement === this.document.body) {
                    this.workspaceTabs()?.focusTab(next);
                }
            }, {injector: this.injector});
        });
        effect(() => {
            this.sceneContext();
            this.hierarchyError.set(null);
            this.usage.set(null);
            this.paletteOpen.set(false);
            this.problemsOpen.set(false);
            this.problemsActive.set(false);
        });
        effect(() => this.runPendingFrame());
        effect(() => this.sceneEditing.blocked.set(this.opening() || this.viewportEditor.authoringGesture()));
        effect(() => {
            if (this.workspaceActionBlocked()) this.propWorkspace.cancelOpening();
        });
    }

    private async markScenePointForAgent(placement: SceneObjectPlacement): Promise<void> {
        if (!placement.position || !this.canAskAgent() || !this.currentObjectPlacement(placement)) return;
        if (!await this.requestRightDrawer('agent') || !this.currentObjectPlacement(placement)) return;
        this.agentSession.markScenePoint({
            workspaceGeneration: this.editorService.workspaceGeneration(),
            sceneId: placement.scene_id,
        }, placement.position);
    }

    protected async capturePlayObservation(): Promise<void> {
        const target = this.playObservationTarget();
        if (!target || this.playObservationPending() || !this.editorService.playing()) return;
        this.playObservationRequested.set(true);
        this.playObservationPending.set(true);
        try {
            await this.agentSession.observePlay(target);
        } finally {
            this.playObservationPending.set(false);
        }
    }

    private withAgentDrawer(open: (drawer: AgentDrawer) => void): void {
        const context = this.sceneContext();
        const drawer = this.agentDrawer();
        if (drawer) {
            open(drawer);
        } else {
            afterNextRender(() => {
                const next = this.agentDrawer();
                if (next && context === this.sceneContext() && this.rightDrawerView() === 'agent') open(next);
            }, {injector: this.injector});
        }
    }

    protected readonly canRunPaletteCommand = (id: EditorActionId): boolean => {
        if (!this.canOpenPalette()) return false;
        const action = EDITOR_ACTIONS[id];
        switch (action.target) {
            case 'editor':
                switch (id) {
                    case 'workspace.ask-agent':
                        return this.canAskAgent();
                    case 'workspace.find-object':
                        return this.workspaceView.availableViews().includes('scene-viewport') && !this.editorService.playing();
                    case 'scene.isolate':
                        return this.workspaceView.activeViewKind() === 'scene-viewport' && this.isolation.enabled();
                    case 'workspace.toggle-assets':
                        return !this.workspaceView.animationView() && !this.workspaceView.gameKeyboardCaptured();
                    case 'workspace.find-asset':
                        return !!this.assets();
                    case 'workspace.find-project-object':
                        return this.canOpenWorldCell() && this.workspaceView.availableViews().includes('world-map');
                    case 'scene.new':
                        return this.canCreateScene();
                    default:
                        return false;
                }
            case 'create':
                return this.objectActionsEnabled() && this.availableObjectActions().includes(action.command);
            case 'workspace':
                return this.workspaceToolbar()?.canPerform(action.command) === true;
            case 'viewport':
                return this.sceneToolbar()?.canPerform(typeof action.command === 'function'
                    ? action.command(this.viewportEditor.settings()) : action.command) === true;
        }
    };

    protected dispatchEditorAction(id: EditorActionId): boolean | undefined {
        const action = EDITOR_ACTIONS[id];
        if (action.target === 'editor') {
            if (id === 'palette.open') return this.openPalette();
            if (!this.canRunPaletteCommand(id)) return false;
            switch (id) {
                case 'workspace.ask-agent':
                    void this.openAgentForInspection();
                    return true;
                case 'workspace.find-object':
                    void this.findObject();
                    return true;
                case 'scene.isolate':
                    void this.isolation.toggle();
                    return true;
                case 'workspace.toggle-assets':
                    this.toggleAssets();
                    return true;
                case 'workspace.find-asset':
                    void this.findAsset();
                    return true;
                case 'workspace.find-project-object':
                    void this.findProjectObject();
                    return true;
                case 'scene.new':
                    return this.openNewScene();
            }
            return false;
        }
        if (action.target === 'create') {
            if (!this.canRunPaletteCommand(id)) return false;
            void this.runObjectAction(action.command);
            return true;
        }
        return action.target === 'workspace'
            ? this.workspaceToolbar()?.dispatch(action.command)
            : this.sceneToolbar()?.dispatch(typeof action.command === 'function'
                ? action.command(this.viewportEditor.settings()) : action.command);
    }

    protected async deleteHierarchyEntity(key: EntityKey): Promise<void> {
        const context = this.sceneContext();
        const editor = this.editorService;
        const generation = editor.workspaceGeneration();
        const current = () => context === this.sceneContext() && !this.workspaceActionBlocked();
        if (!current()) return;

        this.hierarchyError.set(null);
        const accepted = await this.sceneEditing.withCommittedEdit(async () => {
            const before = editor.snapshot();
            if (!current() || before?.mode !== 'edit' || before.transaction !== null ||
                !before.document.entities.some(entity => entity.key === key)) return;

            // Group the temporary selection with the delete so one Undo restores both.
            const label = 'Delete scene object';
            const started = await editor.execute(CommandBuilder.begin(label), generation, before.revision);
            try {
                const selected = await editor.execute(CommandBuilder.select([key]), generation, started.revision);
                const deleted = await editor.execute(CommandBuilder.deleteSelection(), generation, selected.revision);
                await editor.execute(CommandBuilder.commit(), generation, deleted.revision);
            } catch (cause) {
                const latest = editor.snapshot();
                if (context === this.sceneContext() && latest?.transaction === label) {
                    await editor.execute(CommandBuilder.cancel(), generation, latest.revision);
                }
                throw cause;
            }
        });
        if (!accepted && current()) {
            this.hierarchyError.set(this.sceneEditing.error() ?? 'Finish the current edit before deleting the object.');
        }
    }

    protected async reviewFoliageWithAgent(review: FoliageReview): Promise<void> {
        if (!this.canAskAgent() || !await this.requestRightDrawer('agent')) return;
        this.withAgentDrawer(drawer => drawer.reviewFoliage(review));
    }

    protected dismissHierarchyError(): void {
        this.sceneEditing.dismissError(this.hierarchyError());
        this.hierarchyError.set(null);
    }

    protected async selectHierarchyObject(key: EntityKey): Promise<void> {
        this.cancelWorldFrame();
        const selected = this.editorService.selection();
        if (selected.length === 1 && selected[0] === key) return;
        this.hierarchySelecting.set(key);
        const selecting = this.sceneEditing.select(key);
        this.hierarchySelection = selecting;
        try {
            await selecting;
        } finally {
            if (this.hierarchySelection === selecting) {
                this.hierarchySelection = null;
                this.hierarchySelecting.set(null);
            }
        }
    }

    protected async selectHierarchyObjects(keys: readonly EntityKey[]): Promise<void> {
        this.cancelWorldFrame();
        await this.sceneEditing.selectMany(keys);
    }

    protected async frameHierarchyObject(key: EntityKey): Promise<void> {
        const context = this.sceneContext();
        const intent = ++this.frameIntent;
        const current = () => intent === this.frameIntent && context === this.sceneContext();
        if (this.hierarchySelecting() === key) await this.hierarchySelection;
        if (!current()) return;
        if (this.workspaceView.activeViewKind() !== 'scene-viewport' &&
            !await this.requestWorkspaceView('scene-viewport')) return;
        const selection = this.editorService.selection();
        if (selection.length !== 1 || selection[0] !== key) await this.sceneEditing.select(key);
        const updated = this.editorService.selection();
        if (!current() || updated.length !== 1 || updated[0] !== key) return;
        this.pendingFrame.set({intent, context, key});
        // A settled first-click selection can arrive after the last viewport event.
        // Ask for the current native presentation before dispatching the camera action.
        try {
            await this.editorService.refreshViewportStatus();
        } catch {
            // The pending frame can still run on the next viewport status event.
        }
        if (current()) this.runPendingFrame();
    }

    protected cancelWorldFrame(): void {
        this.frameIntent++;
        this.pendingFrame.set(null);
    }

    protected async retryWorldRegion(request: WorldRegionRetryRequest): Promise<void> {
        if (this.worldRegionRetrying() || !this.editorService.playing() ||
            request.run_id !== this.viewportEditor.state()?.region_streaming?.run_id) return;
        this.worldRegionRetryFailure.set(null);
        this.worldRegionRetrying.set(true);
        try {
            await this.viewportEditor.action({type: 'retry_world_region', ...request});
        } catch (error) {
            this.worldRegionRetryFailure.set({
                runId: request.run_id, message: error instanceof Error ? error.message : String(error),
            });
        } finally {
            this.worldRegionRetrying.set(false);
        }
    }

    protected async openWorldForTrail(sceneId: SceneId): Promise<void> {
        this.cancelWorldFrame();
        await this.sceneSwitch.request(sceneId);
    }

    protected async openWorldCell(sceneId: SceneId): Promise<void> {
        await this.revealWorldTarget(sceneId);
    }

    protected async editWorldTerrain(cellId: SceneId): Promise<void> {
        const generation = this.editorService.workspaceGeneration();
        const snapshot = this.editorService.snapshot();
        const cell = snapshot?.project.world_regions?.find(region => region.scene === cellId);
        if (!cell || !snapshot || !this.worldTerrainAvailable() || !this.canOpenWorldCell()) return;
        this.cancelWorldFrame();
        if (snapshot.active_scene_id !== cell.world && !await this.sceneSwitch.request(cell.world)) return;
        const current = () => generation === this.editorService.workspaceGeneration() &&
            this.editorService.snapshot()?.active_scene_id === cell.world;
        if (!current() || !await this.requestWorkspaceView('scene-viewport') || !current()) return;
        this.terrainTargetCell.set(cellId);
    }

    protected async revealWorldObject({hit, ask}: {
        readonly hit: ProjectObjectHit;
        readonly ask: boolean
    }): Promise<void> {
        await this.revealWorldTarget(hit.scene_id, hit.object_key, ask);
    }

    protected async playFromWorldMap(request: { readonly worldId: SceneId; readonly position: Vec3 }): Promise<void> {
        await this.startWorldPlay(request.worldId, request.position);
    }

    protected async inspectSceneObject(key: EntityKey, askAgent = false): Promise<void> {
        const context = this.sceneContext();
        if (!await this.requestWorkspaceView('scene-viewport') || context !== this.sceneContext()) return;
        await this.sceneEditing.select(key);
        const selection = this.editorService.selection();
        if (context !== this.sceneContext() || selection.length !== 1 || selection[0] !== key) return;
        if (askAgent) await this.openAgentForInspection(key);
        else await this.requestRightDrawer('inspector');
    }

    private async findObject(): Promise<void> {
        if (!await this.requestWorkspaceView('scene-viewport')) return;
        this.maximizeScene.set(false);
        this.layout.show('hierarchy');
        this.hierarchy()?.focusSearch();
    }

    private listenForViewportContextMenu(): void {
        if (!this.editorService.nativeAvailable) return;
        const lifetime = inject(DestroyRef);
        let unsubscribe: (() => void) | undefined;
        lifetime.onDestroy(() => unsubscribe?.());
        void listen<SceneViewportContextMenu>('editor://viewport-context-menu', ({payload}) => {
            if (!lifetime.destroyed) void this.openViewportContextMenu(payload);
        }).then(release => {
            if (lifetime.destroyed) release();
            else unsubscribe = release;
        }).catch(() => undefined);
    }

    private readonly searchableObjects = computed(() => objectResults(this.sceneEntities()));
    private readonly searchableAssets = computed(() => assetResults(this.assets()?.searchEntries() ?? []));
    protected readonly paletteDestinations = () => this.searchDestinations();
    private readonly searchDestinations = computed(() => {
        if (this.workspaceActionBlocked() || !this.editorService.snapshot()) return [];
        const editable = this.sceneEditing.ready();
        return [
            ...Object.entries(searchableSettings).map(([key, label]) => ({
                id: 'settings:' + key, label, description: 'Settings · Workspace', keywords: 'settings',
                disabled: !editable && !['appearance', 'layout', 'performance', 'history'].includes(key),
            })),
            ...this.bookmarks.entries().map((entry, index) => ({
                id: 'bookmark:' + entry.name, label: entry.name, keywords: 'bookmark view ' + (index + 1),
                description: 'Bookmark · ' + entry.view.projection, disabled: !this.bookmarks.current(),
            })),
            ...(editable ? this.searchableObjects() : []),
            ...this.searchableAssets(),
        ];
    });

    protected async visitDestination(id: string): Promise<void> {
        const separator = id.indexOf(':');
        const key = id.slice(separator + 1);
        switch (id.slice(0, separator)) {
            case 'object':
                await this.frameHierarchyObject(key);
                return;
            case 'asset': {
                const context = this.sceneContext();
                if (this.workspaceView.animationView() && !await this.requestWorkspaceView('scene-viewport')) return;
                if (context !== this.sceneContext()) return;
                this.maximizeScene.set(false);
                this.layout.show('assets');
                this.assets()?.revealSearchResult(key);
                return;
            }
            case 'bookmark':
                this.bookmarks.visit(key);
                return;
            case 'settings':
                switch (key) {
                    case 'appearance': this.settingsRequested.emit(); break;
                    case 'layout': this.layoutElement()?.nativeElement.querySelector<HTMLButtonElement>('.layout-trigger')?.click(); break;
                    case 'physics': this.openPhysicsLayers(); break;
                    case 'builder': await this.openGameBuilder(); break;
                    case 'worldBuilder': await this.openWorldBuilder({}); break;
                    case 'projectPlan':
                        if (this.canAskAgent() && await this.requestRightDrawer('agent')) this.withAgentDrawer(drawer => drawer.openPlan());
                        break;
                    case 'lights': this.lights()?.show(); break;
                    case 'camera': this.cameraSettings()?.show(); break;
                    case 'history': case 'performance': case 'inspectors': case 'quad':
                        this.showWorkbenchTool(key);
                        break;
                    case 'level': case 'lighting': case 'animation':
                        await this.applyProfile(key);
                        break;
                }
        }
    }

    private async findAsset(): Promise<void> {
        if (this.workspaceView.animationView() && !await this.requestWorkspaceView('scene-viewport')) return;
        this.maximizeScene.set(false);
        this.layout.show('assets');
        this.assets()?.focusSearch();
    }

    private focusRightDrawer(mode: RightDrawerMode): void {
        this.maximizeScene.set(false);
        this.layout.show('details');
        const focus = () => {
            if (this.rightDrawerView() !== mode) return;
            if (mode === 'agent') this.agentDrawer()?.focus();
            else if (mode === 'builder') this.builder()?.focus();
            else if (this.workspaceView.propView()) this.propPanel()?.focusInspector();
            else if (this.sceneInspectorVisible()) this.inspector()?.focus();
            else this.workspaceTabs()?.focusTab(this.workspaceView.activeViewKind());
        };
        afterNextRender(() => {
            if (this.rightDrawerView() !== mode) return;
            const drawer = this.authoringDrawer();
            if (this.showingAuthoringDrawer() && drawer && (drawer.collapsed() || !drawer.isExpanded())) {
                drawer.config.update(config => ({...config, collapsed: false, expanded: true}));
                afterNextRender(focus, {injector: this.injector});
            } else focus();
        }, {injector: this.injector});
    }

    async runObjectAction(
        id: ObjectMenuAction, folder: FolderId | null = null, placement?: SceneObjectPlacement,
    ): Promise<void> {
        const entry = objectMenuEntry(id);
        if (!entry || !this.objectActionsEnabled() || !this.availableObjectActions().includes(id) ||
            this.document.querySelector('dialog[open]')) return;
        if (folder && (!allowsFolder(entry) || !this.hierarchyFoldersEnabled())) return;
        const target = this.draftReview.capture();
        await this.draftReview.run(target, async () => {
            if (!this.objectActionsEnabled() || !this.availableObjectActions().includes(id) ||
                (placement && !this.currentObjectPlacement(placement))) return;
            this.maximizeScene.set(false);
            this.workspaceView.selectView('scene-viewport');
            const action = entry.action;
            if (action.kind === 'browse') {
                this.layout.show('assets');
                this.assets()?.browse(action.asset);
            } else if (action.kind === 'scene-settings') this.lights()?.show();
            else {
                this.creatingObject.set('Creating ' + entry.label + '…');
                this.createdObject.set(null);
                try {
                    if (action.kind === 'primitive') await this.createPrimitive(action.primitive, folder, placement);
                    else await this.createSceneObject(action.command, folder, !placement);
                } finally {
                    this.creatingObject.set(null);
                }
            }
        });
    }

    protected showUsages(key: EntityKey): void {
        if (this.canRevealReference()) this.usage.set({key, context: this.sceneContext()});
    }

    protected async closePropWorkspace(): Promise<void> {
        if (await this.reviewPropNavigation()) this.propWorkspace.close(true, () => this.workspaceTabs()?.focusTab('scene-viewport'));
    }

    async reviewProjectNavigation(): Promise<boolean> {
        if (!this.worldDrafts.canLeaveProject()) return false;
        if (this.builder()?.canLeaveProject() === false) {
            await this.openGameBuilder();
            return false;
        }
        return this.draftReview.run(this.draftReview.capture());
    }

    reviewPropNavigation(): Promise<boolean> {
        return this.propWorkspace.reviewNavigation();
    }

    private runPropAction(id: EditorActionId): boolean {
        const draft = this.propWorkspace.draft();
        if (!draft || draft.draft_revision === undefined) return false;
        switch (id) {
            case 'document.save':
                if (draft.dirty) void this.propWorkspace.saveDraft();
                return true;
            case 'document.undo':
                if (draft.can_undo) void this.propWorkspace.editDraft({type: 'undo'});
                return true;
            case 'document.redo':
                if (draft.can_redo) void this.propWorkspace.editDraft({type: 'redo'});
                return true;
            default:
                return false;
        }
    }

    protected closeUsages(): void {
        this.usage.set(null);
    }

    protected revealUsage(reference: SceneReference): void {
        void this.revealReference(reference.location, reference.field);
    }

    readonly canExport = computed(() => this.projectBuild()?.canExport() === true);
    readonly canConfigureExport = computed(() => this.projectExportSettings()?.canShow() === true);

    openExportSettings(): void {
        this.projectExportSettings()?.show();
    }

    exportGame(): void {
        void this.projectBuild()?.exportProject();
    }

    protected openProblems(): void {
        this.problemsActive.set(true);
        this.problemsOpen.set(true);
    }

    protected revealProblem(problem: EditorProblem): void {
        if (problem.scan && problem.location.kind === 'entity') {
            this.layout.show('hierarchy');
            void this.frameHierarchyObject(problem.location.key);
            return;
        }
        void this.revealReference(problem.location, problem.field);
    }

    protected async repairSceneDependency(request: SceneDependencyRequest): Promise<void> {
        const before = this.editorService.snapshot();
        const {action, owner} = request;
        if (!this.canRevealReference() || before?.mode !== 'edit' || before.revision !== request.revision ||
            !before.document.entities.some(entity => entity.key === owner.key)) return;
        const current = () => {
            const snapshot = this.editorService.snapshot();
            const nativeGeneration = this.viewportEditor.state()?.workspace_generation;
            return this.editorService.workspaceGeneration() === request.generation &&
                (nativeGeneration == null || nativeGeneration === request.nativeGeneration) &&
                snapshot?.mode === 'edit' && snapshot.active_scene_id === request.scene &&
                snapshot.scene_revision === before.scene_revision;
        };
        if (!current() || !await this.reviewProjectNavigation() || !current() ||
            this.editorService.snapshot()?.revision !== request.revision) return;
        const inspect = async (field?: string) => {
            if (!current()) return;
            this.workspaceView.selectView('scene-viewport');
            await this.revealReference({kind: 'entity', key: owner.key, componentId: owner.component_id ?? undefined}, field);
        };
        switch (action.kind) {
            case 'inspector':
                await inspect();
                return;
            case 'script':
                await inspect(action.field ?? '$script');
                return;
            case 'prop':
                if (await this.propWorkspace.openInstance(action.key)) {
                    if (current()) this.workspaceTabs()?.focusTab('prop-workspace');
                    return;
                }
                break;
            case 'animation': {
                const key = action.key ?? owner.key;
                if (action.key && !before.document.entities.some(entity => entity.key === key && entity.animation?.enabled)) break;
                await this.sceneEditing.select(key);
                if (!current() || this.sceneEditing.entity()?.key !== key) return;
                if (!action.key) {
                    this.animationPreview.openAuthored();
                    this.workspaceTabs()?.focusTab('animation-workspace');
                    return;
                }
                this.animationPreview.library.set('imported');
                this.workspaceView.selectView('animation-workspace', 'scene');
                this.animationPreview.chooseScope('scene');
                this.workspaceTabs()?.focusTab('animation-workspace');
                return;
            }
            case 'animator':
                if (this.animatorAssets.supported() && await this.animatorWorkspace.open(action.asset_id)) {
                    if (current()) this.workspaceTabs()?.focusTab('animation-controller');
                    return;
                }
                break;
            case 'controls_graph':
                if (!this.controlsGraph.supported()) break;
                await this.sceneEditing.select(owner.key);
                if (!current() || this.sceneEditing.entity()?.key !== owner.key) return;
                if (await this.controlsGraph.open(action.asset_id)) {
                    if (current()) this.workspaceTabs()?.focusTab('controls-graph');
                    return;
                }
                break;
        }
        await inspect();
    }

    private async revealReference(location: ProblemLocation, field?: string): Promise<void> {
        if (!this.canRevealReference()) return;
        switch (location.kind) {
            case 'build':
                this.projectBuild()?.revealExportFailure();
                return;
            case 'camera':
                this.cameraSettings()?.show(true, location.mode);
                return;
            case 'binding':
                this.sceneActions()?.revealBinding(location.name);
                return;
            case 'entity': {
                const target = this.draftReview.capture();
                const from = this.workspaceView.activeViewKind();
                const current = () => this.draftReview.current(target) && this.canRevealReference();
                if ((from !== 'scene-viewport' || this.rightDrawerMode() === 'agent') &&
                    !await this.draftReview.run(target)) return;
                if (!current() || this.workspaceView.activeViewKind() !== from) return;

                await this.sceneEditing.select(location.key);
                if (!current() || this.sceneEditing.entity()?.key !== location.key ||
                    this.workspaceView.activeViewKind() !== from) return;
                this.maximizeScene.set(false);
                this.workspaceView.selectView('scene-viewport');
                if (location.section === 'hierarchy') {
                    this.layout.show('hierarchy');
                } else {
                    this.layout.show('details');
                    this.rightDrawerMode.set('inspector');
                }
                afterNextRender(() => {
                    if (!current() || this.workspaceView.activeViewKind() !== 'scene-viewport' ||
                        this.sceneEditing.entity()?.key !== location.key) return;
                    if (location.section === 'hierarchy') this.hierarchy()?.revealEntity(location.key);
                    else this.inspector()?.revealReference(location.key, location.componentId, location.section, location.slot, field);
                }, {injector: this.injector});
            }
        }
    }

    protected async reparentEntity(request: HierarchyReparentRequest): Promise<void> {
        const context = this.sceneContext();
        this.hierarchyError.set(null);
        const accepted = await this.sceneEditing.withCommittedEdit(async () => {
            if (context !== this.sceneContext()) return;
            await this.editorService.execute(request.keys && this.batchParentingEnabled()
                ? {type: 'reparent_objects', keys: request.keys, parent: request.parent, keep_world: request.keepWorld ?? true}
                : CommandBuilder.reparent(request.key, request.parent, true));
        });
        if (!accepted && context === this.sceneContext()) this.hierarchyError.set(this.sceneEditing.error() ?? 'Finish the current edit and try changing the parent again.');
    }

    private runPendingFrame(): void {
        const pending = this.pendingFrame();
        if (!pending) return;
        const {intent, context, key} = pending;
        const snapshot = this.editorService.snapshot();
        if (!snapshot || context !== this.sceneContext() || intent !== this.frameIntent ||
            this.workspaceView.activeViewKind() !== 'scene-viewport' || snapshot.mode !== 'edit' ||
            (key && (snapshot.selection.length !== 1 || snapshot.selection[0] !== key))) {
            this.pendingFrame.set(null);
            return;
        }
        const viewport = this.editorService.viewport();
        const load = viewport?.scene_load;
        if (viewport?.error && (!load || load.scene_id === snapshot.active_scene_id)) {
            this.pendingFrame.set(null);
            return;
        }
        if (!viewport?.visible || this.viewportEditor.settings().view !== 'scene' ||
            (load && (load.scene_id !== snapshot.active_scene_id || load.scene_revision < snapshot.scene_revision ||
                load.stage !== 'presented'))) return;
        if (this.sceneToolbar()?.dispatch(EDITOR_ACTIONS['scene.frame'].command)) this.pendingFrame.set(null);
    }

    private async revealWorldTarget(sceneId: SceneId, key?: EntityKey, ask = false): Promise<void> {
        if (!this.sceneSwitch.canSwitch()) return;
        this.worldRevealError.set(null);
        const intent = ++this.frameIntent;
        const generation = this.editorService.workspaceGeneration();
        const initial = this.editorService.snapshot();
        if (!initial || initial.mode !== 'edit') return;
        const current = () => generation === this.editorService.workspaceGeneration() &&
            intent === this.frameIntent && this.editorService.snapshot()?.active_scene_id === sceneId;
        const changesScene = initial.active_scene_id !== sceneId;
        if (changesScene && !await this.sceneSwitch.request(sceneId)) return;
        if (!current() || this.workspaceView.activeViewKind() !== 'world-map') return;
        const opened = this.editorService.snapshot();
        if (!opened) return;
        if (key && !opened.document.entities.some(entity => entity.key === key)) {
            this.worldRevealError.set('That object has moved or been removed. Search the current project again.');
            return;
        }

        const keys = key ? [key] : [];
        const matchesSelection = () => {
            const selected = this.editorService.selection();
            return selected.length === keys.length && keys.every((expected, index) => selected[index] === expected);
        };
        if (!matchesSelection()) {
            try {
                // The scene switch already committed any local draft. Queue selection
                // behind receipt reads using the acknowledged new scene revision.
                if (changesScene) await this.editorService.execute(CommandBuilder.select(keys), generation, opened.revision);
                else await this.sceneEditing.selectMany(keys);
            } catch (error) {
                if (current()) this.worldRevealError.set(error instanceof Error ? error.message : String(error));
                return;
            }
            if (!current() || this.workspaceView.activeViewKind() !== 'world-map') return;
            if (!matchesSelection()) {
                this.worldRevealError.set(this.sceneEditing.error() ?? 'The object could not be selected. Try again.');
                return;
            }
        }
        if (!await this.requestWorkspaceView('scene-viewport') || !current()) return;
        this.pendingFrame.set({intent, context: this.sceneContext(), key});
        if (ask && key) await this.openAgentForInspection(key);
    }

    private async findProjectObject(): Promise<void> {
        if (!await this.requestWorkspaceView('world-map')) return;
        const context = this.sceneContext();
        const search = () => {
            if (context === this.sceneContext() && this.workspaceView.worldView()) this.worldMap()?.showSearch();
        };
        if (this.worldMap()) search();
        else afterNextRender(search, {injector: this.injector});
    }

    private async startWorldPlay(
        worldId: SceneId, position: Vec3, context?: SceneViewportContextMenu,
    ): Promise<void> {
        if (this.startingWorldPlay() || this.workspaceActionBlocked() || this.editorService.playing()) return;
        this.worldPlayError.set(null);
        this.hierarchyError.set(null);
        this.startingWorldPlay.set(true);
        try {
            const accepted = await this.sceneEditing.withCommittedEdit(async () => {
                await this.editorService.playFromHere(worldId, position, undefined, context && {
                    nativeGeneration: context.workspace_generation, expectedRevision: context.revision,
                });
            });
            if (!accepted) {
                const message = this.sceneEditing.error() ?? 'Could not start Play at that point.';
                this.worldPlayError.set(message);
                this.hierarchyError.set(message);
            }
        } finally {
            this.startingWorldPlay.set(false);
        }
    }

    private playMenuItem(context: SceneViewportContextMenu): ContextMenuItem | null {
        const point = context.play_position;
        if (!Array.isArray(point) || point.length !== 3 || !point.every(value =>
            typeof value === 'number' && Number.isFinite(Math.fround(value)))) return null;
        const project = this.editorService.snapshot()?.project;
        const world = project?.world_regions?.find(region => region.scene === context.scene_id)?.world ?? context.scene_id;
        return {
            kind: 'action', id: 'scene.play-from-here', label: 'Play From Here',
            disabled: this.startingWorldPlay(), destructive: false,
            execute: () => this.startWorldPlay(world, point, context),
        };
    }

    private async openViewportContextMenu(context: SceneViewportContextMenu): Promise<void> {
        const scope = this.sceneMenuScope();
        if (!context || !scope || this.nativeSceneMenuPending || !this.workspaceMenuAvailable(true) ||
            !this.currentObjectPlacement(context) || !Number.isFinite(context.client_x) || !Number.isFinite(context.client_y)) return;
        const viewport = this.sceneSurface()?.nativeElement;
        const surface = viewport?.querySelector<HTMLElement>('.surface');
        if (!surface) return;
        const {left, top, right, bottom, width, height} = surface.getBoundingClientRect();
        const x = context.client_x, y = context.client_y;
        if (width <= 0 || height <= 0 || x < left - 2 || x > right + 2 || y < top - 2 || y > bottom + 2) return;
        const placement = scenePoint(context.position) ? context : {...context, position: null};
        const actions: Extract<ContextMenuItem, { kind: 'action' }>[] = [];
        const toNativeItem = (item: ContextMenuItem): SceneMenuItem => {
            if (item.kind === 'separator') return {kind: 'separator'};
            if (item.kind === 'submenu') return {
                kind: 'submenu',
                label: item.label,
                children: item.children.map(toNativeItem)
            };
            return {kind: 'action', id: actions.push(item), label: item.label, disabled: item.disabled};
        };
        const menu = [...this.workspaceContextMenu(placement), ...this.sceneMeasurementActions(context.measurement_position)];
        const play = this.playMenuItem(context);
        const items = (play ? [...menu, {
            kind: 'separator',
            id: 'scene.play-from-here-separator'
        } as const, play] : menu).map(toNativeItem);
        this.nativeSceneMenuPending = true;
        try {
            const selected = await this.viewportEditor.openSceneContextMenu(x, y, items);
            const action = selected === null ? undefined : actions[selected - 1];
            if (action && !action.disabled && !this.destroyRef.destroyed && this.sceneMenuScope() === scope &&
                this.workspaceMenuAvailable(true) && this.currentObjectPlacement(context)) await action.execute();
        } catch (error) {
            const detail = error instanceof Error ? error.message : String(error);
            this.hierarchyError.set('Could not open the Scene menu. ' + detail);
        } finally {
            this.nativeSceneMenuPending = false;
        }
    }

    private sceneMeasurementActions(point: unknown): readonly ContextMenuItem[] {
        const measurement = this.sceneMeasurement();
        const actions: ContextMenuItem[] = [];
        if (scenePoint(point)) {
            const start = measurement?.distance === undefined ? measurement?.start : undefined;
            actions.push({
                kind: 'action', id: 'scene.measure-point', label: start ? 'Measure to Here' : 'Start Measurement',
                destructive: false, disabled: false,
                execute: () => this.sceneMeasurement.set(start ? {
                    start, distance: Math.hypot(point[0] - start[0], point[1] - start[1], point[2] - start[2]),
                } : {start: point}),
            });
        }
        if (measurement) actions.push({
            kind: 'action', id: 'scene.clear-measurement', label: 'Clear Measurement',
            destructive: false, disabled: false, execute: () => this.sceneMeasurement.set(null),
        });
        return actions;
    }

    protected async editHierarchyFolder(command: HierarchyFolderCommand): Promise<void> {
        if (!this.hierarchyFoldersEnabled() || this.workspaceActionBlocked()) return;
        const context = this.sceneContext();
        this.hierarchyError.set(null);
        const accepted = await this.sceneEditing.withCommittedEdit(async () => {
            if (context === this.sceneContext() && !this.workspaceActionBlocked()) {
                await this.editorService.execute(command);
            }
        });
        if (!accepted && context === this.sceneContext()) {
            this.hierarchyError.set(this.sceneEditing.error() ?? 'Finish the current edit and try again.');
        }
    }

    private async createSceneObject(command: EditorCommand, folder: FolderId | null, focusHierarchy: boolean): Promise<void> {
        const context = this.sceneContext();
        this.hierarchyError.set(null);
        const accepted = await this.sceneEditing.withCommittedEdit(async () => {
            if (context !== this.sceneContext() || this.workspaceActionBlocked()) return;
            const current = this.editorService.snapshot();
            if (!current) return;
            const generation = this.editorService.workspaceGeneration();
            const create = (revision: number) => this.editorService.execute(command, generation, revision);
            const snapshot = folder
                ? await this.createInFolder(create, folder, generation, current.revision)
                : await create(current.revision);
            if (context !== this.sceneContext()) return;
            this.revealCreatedObject(snapshot, context, focusHierarchy);
        });
        if (context !== this.sceneContext()) return;
        if (!accepted) {
            this.hierarchyError.set(this.sceneEditing.error() ?? 'Finish the current edit before creating the object.');
        }
    }

    private revealCreatedObject(snapshot: EditorSnapshot, context: string, focusHierarchy: boolean): void {
        const key = snapshot.selection[0];
        if (!key || context !== this.sceneContext()) return;
        this.rightDrawerMode.set('inspector');
        // Keep the visible Hierarchy on compact layouts that can only show one side at a time.
        if (!this.layout.compact() || !this.layout.hierarchy()) this.layout.show('details');
        const drawer = this.authoringDrawer();
        if (drawer && (drawer.collapsed() || !drawer.isExpanded())) {
            drawer.config.update(config => ({...config, collapsed: false, expanded: true}));
        }
        if (this.layout.hierarchy()) this.hierarchy()?.revealEntity(key, {focus: focusHierarchy});
        const name = snapshot.document.entities.find(entity => entity.key === key)?.name;
        if (name) this.createdObject.set({key, context, name});
    }

    async createPrimitive(
        kind: PrimitiveKind, folder: FolderId | null = null, placement?: SceneObjectPlacement,
    ): Promise<void> {
        const context = this.sceneContext();
        const editor = this.editorService;
        const generation = editor.workspaceGeneration();
        if (this.workspaceActionBlocked()) return;

        this.hierarchyError.set(null);
        const current = () => context === this.sceneContext() && !this.workspaceActionBlocked();
        const accepted = await this.sceneEditing.withCommittedEdit(async () => {
            const before = editor.snapshot();
            if (!current() || !before) return;
            const {active_scene_id: sceneId, revision} = before;
            const scope = await editor.authoringScope(generation);
            if (!current()) return;
            if (scope.revision !== revision || editor.snapshot()?.revision !== revision ||
                (placement && (placement.revision !== revision || placement.workspace_generation !== scope.nativeGeneration))) {
                throw new Error('The scene changed while preparing the object. Choose the object again.');
            }

            const {asset, snapshot: registered} = await editor.ensurePrimitive(kind, scope);
            if (!current()) return;
            try {
                const active = await editor.authoringScope(generation);
                if (!current()) return;
                if (active.nativeGeneration !== scope.nativeGeneration || active.revision !== registered.revision ||
                    editor.snapshot()?.revision !== registered.revision || registered.active_scene_id !== sceneId) {
                    throw new Error('The project changed while preparing the object. Choose the object again.');
                }
                const position: Vec3 = placement?.position ?? [0, 0, 0];
                const create = (nextRevision: number) =>
                    editor.importModel(asset.path, position, generation, nextRevision, {
                        nativeGeneration: scope.nativeGeneration,
                        sceneId
                    });
                const placed = folder
                    ? await this.createInFolder(create, folder, generation, registered.revision)
                    : await create(registered.revision);
                if (current()) this.revealCreatedObject(placed, context, !placement);
            } catch (cause) {
                const detail = cause instanceof Error ? cause.message : String(cause);
                throw new Error(`${asset.name} is available in Assets. ${detail}`, {cause});
            }
        });
        if (!accepted && current()) {
            this.hierarchyError.set(this.sceneEditing.error() ?? 'Finish the current edit before creating the object.');
        }
    }

    private async createInFolder(
        create: (revision: number) => Promise<EditorSnapshot>, folder: FolderId, generation: number, revision: number,
    ) {
        const editor = this.editorService;
        const started = await editor.execute({type: 'begin_transaction', label: 'Create object in folder'}, generation, revision);
        try {
            const created = await create(started.revision);
            const key = created.selection[0];
            if (!key) throw new Error('The editor did not select the new object.');
            const placed = await editor.execute({type: 'move_roots_to_folder', roots: [key], folder}, generation, created.revision);
            return await editor.execute({type: 'commit_transaction'}, generation, placed.revision);
        } catch (cause) {
            if (editor.workspaceGeneration() === generation && started.transaction &&
                editor.snapshot()?.transaction === started.transaction) {
                await editor.execute({type: 'cancel_transaction'}, generation, editor.snapshot()?.revision);
            }
            throw cause;
        }
    }
}
