import {readGameplayInspection, type GameplayInspection} from './gameplay-inspection';
import type {GameplayTemplate} from '../project/project.service';
import {
    readUiCatalog,
    readUiPreview,
    readUiRecord,
    type UiDocument,
    type UiDocumentAsset,
    type UiDocumentRecord,
    type UiSlot,
    type UiWidgetPreview
} from './ui-document.models';
import {
    type MaterialAsset, type MaterialDefinition, type MaterialRecord, readMaterialCatalog, readMaterialRecord,
} from './material-assets.models';
import {type MaterialEffectPreview, readMaterialEffectPreview} from './material-effect.models';
import {type ShaderGraph, readShaderGraph} from './shader-graph.models';
import {type AudioClipDetails, readAudioClipDetails} from './audio-clip.models';
import {
    type GlbPackImportResult, type GlbPackPreset, type GlbPackReview, type GlbReimportResult, type GlbReimportReview,
    readGlbPackFiles, readGlbPackReview, readGlbReimportReview,
} from './glb-pack-import.models';
import {MAX_NAVIGATION_CELLS, type SceneNavigationCell, validNavigationCell} from './npc-navigation.models';
import {readSkyPanoramas, type SkyPanoramaAsset, type SkyPanoramaScope} from './sky.models';
import {
    type ControlActionSample,
    type ControlGraph,
    type ControlGraphAsset,
    type ControlGraphCapture,
    type ControlGraphDocument,
    type ControlGraphProbe,
    readControlGraphCatalog,
    readControlGraphDocument,
    readControlGraphProbe,
} from './controls-graph.models';
import {computed, DestroyRef, inject, linkedSignal, Service, signal} from '@angular/core';
import {EDITOR_TRANSPORT} from './editor-transport';
import {RecentProjectsService} from '../project/recent-projects.service';
import type {UnlistenFn} from '@tauri-apps/api/event';
import {
    type AnimatorActorValidation,
    type AnimatorAsset,
    type AnimatorAssetCapture,
    type AnimatorDocument,
    type AnimatorGraph,
    readAnimatorCatalog,
    readAnimatorDocument,
    readAnimatorValidation,
} from './animator.models';
import {EditorClientError} from './editor-client-error';
import type {RecoveryReview, SaveFileReport} from './document-persistence.models';
import {
    type InputActionMap,
    type InputActionsAsset,
    type InputActionsCapture,
    type InputActionsDocument,
    readInputActionsAsset,
    readInputActionsCatalog,
    readInputActionsDocument,
} from '../game-input/input-actions.models';
import {applyEditorUpdate, validEditorSnapshot} from './editor-updates';
import {editorReceiptCursor, readEditorChangePage} from './editor-change-feed';
import {ViewportAttachment} from './viewport/viewport-attachment';
import {validGameplayModules} from './gameplay-modules';
import {validScriptDescriptors} from './object-scripts.models';
import {type SceneVerificationReport, validSceneVerification} from './scene-verification.models';
import {validCollider, validComponentTypes} from './editor-components';
import {CameraPreviewController, readCameraPreview} from './camera-preview';
import {validMachineDescriptor} from './state-machine.models';
import {
    type FeedbackBusMix,
    type FeedbackCueAssignment,
    type FeedbackCueDraft,
    readFeedbackCueDraft,
    validCuePath
} from './feedback-audio.models';
import {
    type AnimationPreview,
    type AnimationReview,
    readAnimationPreview,
    readAnimationReview
} from './animation.models';
import {
    type AnimationWorkspaceTarget,
    type ImportedKeyPage,
    readScopedAnimationPreview,
    type ScopedAnimationPreview,
} from './animation-workspace.models';
import {
    type AuthoredClip,
    type AuthoredClipPreviewRequest,
    type ClipAssetDocument,
    type ClipAssetIndex,
    type ClipAssetSave,
    type ClipAssetVersion,
    type ClipDraftOperation,
    type ClipTimelineDraft,
    type ClipTimelinePreviewRequest,
    readAuthoredClipPreview,
    validateClipKeys,
    type SavedClipTimeline,
    type TimelineKeyMove,
    type VisualClipPreview,
} from './authored-clip.models';
import {readRuntimeInspection, type RuntimeInspection} from './runtime-inspection';
import type {TerrainCommitRequest, TerrainEditScope, TerrainTileDraft} from './terrain.models';
import {type EnvironmentPreview, type EnvironmentPreviewRequest, readEnvironmentPreview} from './environment-profiles.models';
import {
    type PlaytestComparison, type PlaytestRouteSummary, type PlaytestStatus, readPlaytestComparison,
    readPlaytestOpen, readPlaytestStatus, readPlaytestSummary,
} from './playtest.models';
import {
    type ProbeGridBakeRequest, type ProbeGridBakeResult, type ProbeGridBakeScope, readProbeGridBake, readProbeGridCancel,
} from './probe-grid.models';
import {
    type BiomePreview, type BiomePreviewControl, type BiomePreviewRequest, type BiomeRule, type BiomeRuleRevision,
    type KeepBiomeFoliageRequest, readBiomePreview, readBiomeRule, readBiomeRuleRevision,
} from './biome.models';
import {
    readWaterPreview, readWaterRecipe, readWatershedPreview, type CancelWatershedRequest, type WaterPreview, type WaterPreviewControl,
    type WaterRecipe, type WaterSurfaceRequest, type WatershedPreview, type WatershedRequest,
} from './water.models';
import type {
    FoliageDraft,
    FoliagePreview,
    FoliageReview,
    ProjectObjectSearch,
    WorldCanopyStatus,
    WorldClearPreview,
    WorldClearRequest,
    WorldClearReview,
    WorldGridDraft,
    WorldGridPreview,
    WorldGridReview,
    WorldTrail,
    WorldTrailDraft,
    WorldTrailPreview,
    WorldTrailReview
} from './world-authoring.models';
import type {
    AssetOperation,
    BuildLaunchResult,
    CollisionSnapshot,
    EditorCapabilities,
    EditorCommand,
    EditorCommandRequest,
    EditorSnapshot,
    EntityKey,
    MaterialOverride,
    ModelAsset,
    PlayTransformReviewDto,
    Prefab,
    PrimitiveKind,
    ProjectAssetFile,
    ProjectBuildPreparation,
    ProjectBuildResult,
    SceneId,
    Vec3,
    ViewportBounds,
    ViewportInput,
    ViewportStatus,
} from './editor.models';
import {isSceneSchemaVersion} from './editor.models';
import type {
    LinkedPrefabOverrideResolution,
    LinkedPrefabOverrideReview,
    LinkedPrefabProperty,
    LinkedPrefabRecoveryReview,
    LinkedPrefabStatus,
    PrefabSourceDocument,
    PrefabSourceDraft,
    PrefabSourceSave,
    PrefabSourceValidation,
    PropAddress
} from './linked-prefabs.models';
import {type LinkedPropAddress, readLinkedPropAddress} from './linked-prefabs.models';

export {EditorClientError, type EditorErrorKind} from './editor-client-error';

export interface ProjectOpenOptions {
    readonly expectedGeneration?: number;
    readonly expectedRevision?: number | null;
    readonly discardUnsaved?: boolean;
}

export interface AdditiveEditorScenes {
    readonly scene_ids: readonly SceneId[];
    readonly max_scenes: number;
}

export interface WorkspaceAssetScope {
    readonly workspaceGeneration: number;
    readonly nativeGeneration: number;
    readonly revision: number;
}
export type InputActionsScope = WorkspaceAssetScope;

export interface EditorCommandOutcome {
    readonly id: number;
    readonly command: EditorCommand['type'];
    readonly workspaceGeneration: number;
    readonly expectedRevision: number | null;
    readonly acceptedRevision: number | null;
    readonly outcome: 'accepted' | 'rejected';
}

const COMMAND_OUTCOME_LIMIT = 64;

function isModelCatalogueAsset(asset: ModelAsset | ProjectAssetFile): asset is ModelAsset {
    return asset.kind === undefined || asset.kind === 'model' || asset.kind === 'prefab' || asset.kind === 'audio_clip';
}

/** One authoritative document queue. UI drafts and input bindings stay in their owners. */
@Service()
export class EditorService {
    private readonly transport = inject(EDITOR_TRANSPORT);
    private readonly recentProjects = inject(RecentProjectsService);
    readonly nativeAvailable = this.transport.available;
    private readonly commandOutcomeState = signal<readonly EditorCommandOutcome[]>([]);
    readonly commandOutcomes = this.commandOutcomeState.asReadonly();
    private nextCommandId = 0;
    private changesCursor = 0;
    private changesGeneration = 0;
    private resumePending: Promise<EditorSnapshot> | null = null;
    private deferredChangeWake: {generation: number; cursor: number} | null = null;
    private stopWatchingChanges: (() => void) | null = null;
    private startingChangeWatch = false;
    private readonly destroyRef = inject(DestroyRef);
    private readonly snapshotState = signal<EditorSnapshot | null>(null);
    readonly snapshot = this.snapshotState.asReadonly();
    private readonly workspaceGenerationState = signal(0);
    readonly workspaceGeneration = this.workspaceGenerationState.asReadonly();
    private readonly builderAppliedState = signal(0);
    readonly builderApplied = this.builderAppliedState.asReadonly();
    private readonly savedFilesState = signal<{generation: number; files: readonly SaveFileReport[]} | null>(null);
    readonly savedFiles = computed(() => {
        const report = this.savedFilesState();
        return report?.generation === this.workspaceGeneration() ? report.files : [];
    });
    readonly document = computed(() => this.snapshotState()?.document ?? null);
    readonly selection = computed(() => this.snapshotState()?.selection ?? []);
    readonly dirty = computed(() => this.snapshotState()?.dirty ?? false);
    readonly playing = computed(() => this.snapshotState()?.mode === 'play');
    private readonly capabilitiesState = signal<EditorCapabilities | null>(null);
    readonly capabilities = computed(() => {
        const native = this.capabilitiesState();
        if (!native) return null;
        const scripts = this.catalogueFilesState().flatMap(file => file.script_descriptor ? [file.script_descriptor] : []);
        if (!scripts.length || !validScriptDescriptors(scripts)) return native;
        return {...native, object_scripts: [...native.object_scripts ?? [], ...scripts]};
    });
    private readonly assetsState = signal<readonly ModelAsset[] | null>(null);
    readonly modelAssets = this.assetsState.asReadonly();
    private readonly catalogueFilesState = linkedSignal({
        source: this.workspaceGeneration,
        computation: (): readonly ProjectAssetFile[] => [],
    });
    readonly catalogueFiles = this.catalogueFilesState.asReadonly();
    private assetCatalogStale = false;
    private readonly assetCatalogVersionState = signal(0);
    readonly assetCatalogVersion = this.assetCatalogVersionState.asReadonly();
    private readonly authoredClipCatalogVersionState = signal(0);
    readonly authoredClipCatalogVersion = this.authoredClipCatalogVersionState.asReadonly();
    private readonly collisionsState = signal<CollisionSnapshot | null>(null);
    readonly collisions = this.collisionsState.asReadonly();
    readonly cameraPreview = new CameraPreviewController({
        open: async definition => readCameraPreview(
            await this.native<unknown>('editor_camera_preview_open', {...definition})),
        sample: async (token, nextSample, intent) => readCameraPreview(
            await this.native<unknown>('editor_camera_preview_sample', {token, nextSample, intent})),
        // An in-flight Open can finish during service teardown; its token still needs to be closed.
        close: token => this.transport.invoke<void>('editor_camera_preview_close', {token}),
    });
    private readonly viewportAttachment = new ViewportAttachment({
        nativeAvailable: this.nativeAvailable,
        loadCapabilities: () => this.loadCapabilities(),
        assertNative: operation => this.assertNative(operation),
        invoke: (operation, args) => this.native(operation, args),
        recordError: (operation, cause) => this.recordError(operation, cause),
    });
    private readonly errorState = signal<EditorClientError | null>(null);
    readonly error = this.errorState.asReadonly();
    private readonly pendingState = signal(0);
    readonly pending = this.pendingState.asReadonly();
    readonly busy = computed(() => this.pendingState() > 0);
    private queue: Promise<void> = Promise.resolve();
    private capabilitiesRequest: Promise<EditorCapabilities> | null = null;
    private assetRequest: { generation: number; promise: Promise<readonly ModelAsset[]> } | null = null;
    private destroyed = false;
    readonly viewport = this.viewportAttachment.status;

    constructor() {
        this.destroyRef.onDestroy(() => {
            this.cameraPreview.close();
            this.stopWatchingChanges?.();
            this.destroyed = true;
            this.viewportAttachment.destroy();
        });
    }

    loadCapabilities(): Promise<EditorCapabilities> {
        const current = this.capabilitiesState();
        if (current) return Promise.resolve(current);
        if (this.capabilitiesRequest) return this.capabilitiesRequest;
        this.capabilitiesRequest = this.native<EditorCapabilities>('editor_capabilities')
            .then((capabilities) => {
                if (capabilities.protocol_version !== 2 || !isSceneSchemaVersion(capabilities.scene_schema_version)) {
                    throw new EditorClientError(
                        'backend',
                        'editor_capabilities',
                        'The native editor protocol or scene schema is incompatible with this frontend.',
                    );
                }
                if (capabilities.gameplay_modules !== undefined && !validGameplayModules(capabilities.gameplay_modules)) {
                    throw new EditorClientError(
                        'backend',
                        'editor_capabilities',
                        'The native editor returned invalid gameplay module metadata.',
                    );
                }
                if (capabilities.object_scripts !== undefined && !validScriptDescriptors(capabilities.object_scripts)) {
                    throw new EditorClientError('backend', 'editor_capabilities', 'The native editor returned invalid Script metadata.');
                }
                if (capabilities.component_types !== undefined && !validComponentTypes(capabilities.component_types)) {
                    throw new EditorClientError('backend', 'editor_capabilities', 'The native editor returned invalid component metadata.');
                }
                if (capabilities.state_machines !== undefined && !validMachineDescriptor(capabilities.state_machines)) {
                    throw new EditorClientError('backend', 'editor_capabilities', 'The native state-machine definition is incompatible with this frontend.');
                }
                this.capabilitiesState.set(capabilities);
                this.watchChanges();
                return capabilities;
            })
            .catch((cause: unknown) => {
                throw this.recordError('editor_capabilities', cause);
            })
            .finally(() => {
                this.capabilitiesRequest = null;
            });
        return this.capabilitiesRequest;
    }

    open(assetRoot: string, scenePath: string): Promise<EditorSnapshot> {
        return this.enqueue('editor_open', async () => {
            const result = await this.native<EditorSnapshot>('editor_open', {assetRoot, scenePath});
            return this.accept(result, true);
        });
    }

    async chooseProjectManifest(): Promise<string | null> {
        try {
            return await this.native<string | null>('choose_project_manifest');
        } catch (cause: unknown) {
            throw this.recordError('choose_project_manifest', cause);
        }
    }

    async confirmProjectDiscard(): Promise<boolean> {
        try {
            return await this.native<boolean>('confirm_project_discard');
        } catch (cause: unknown) {
            throw this.recordError('confirm_project_discard', cause);
        }
    }

    requestExit(expectedGeneration?: number, expectedRevision?: number | null): Promise<boolean> {
        return this.enqueue('editor_exit', () => {
            this.requireGeneration(expectedGeneration);
            return this.native<boolean>('editor_exit', {
                expectedRevision: expectedRevision === undefined ? this.snapshotState()?.revision ?? null : expectedRevision,
            });
        }, true, expectedGeneration);
    }

    openProject(manifestPath: string, options: ProjectOpenOptions = {}): Promise<EditorSnapshot> {
        // Capture the reviewed revision now, rather than after queued edits finish.
        const expectedRevision = options.expectedRevision === undefined
            ? this.snapshotState()?.revision ?? null
            : options.expectedRevision;
        return this.enqueue('editor_open_project', async () => {
            this.requireGeneration(options.expectedGeneration);
            const result = await this.native<EditorSnapshot>('editor_open_project', {
                manifestPath,
                expectedRevision,
                discardUnsaved: options.discardUnsaved ?? false,
            });
            const opened = this.accept(result, true);
            const scene = opened.project.scenes.find(item => item.id === opened.active_scene_id);
            this.recentProjects.remember(manifestPath, opened.project.name,
                scene ? this.assetThumbnail(scene.asset_path) : Promise.resolve(null));
            return opened;
        }, false, options.expectedGeneration);
    }

    setSceneWarmingMode(mode: import('./viewport-editor.models').EditorWarmingMode, expectedGeneration: number): Promise<number> {
        return this.native<number>('editor_set_scene_warming_mode', {mode, expectedGeneration});
    }

    async checkScenes(sceneId: SceneId, expectedRevision: number, expectedGeneration: number | null): Promise<SceneVerificationReport> {
        const result = await this.native<unknown>('editor_check_scenes', {
            sceneId,
            expectedRevision,
            expectedGeneration
        });
        if (!validSceneVerification(result)) {
            throw new EditorClientError('backend', 'editor_check_scenes', 'The native scene verification report was invalid.');
        }
        return result;
    }

    async bakeTerrainCollider(key: string): Promise<import('./editor.models').TerrainCollider> {
        const generation = this.workspaceGeneration();
        const scope = await this.authoringScope(generation);
        const result = await this.native<unknown>('editor_bake_terrain_collider', {
            key, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        if (!validCollider(result) || result.kind !== 'heightfield') throw new Error('Could not read the baked terrain grid.');
        if (this.workspaceGeneration() !== generation || this.snapshot()?.revision !== scope.revision ||
            this.snapshot()?.selection[0] !== key) throw new Error('The selected mesh changed during the terrain bake.');
        return result;
    }

    async bakeMeshCollider(key: string, kind: import('./editor.models').MeshCollider['kind']): Promise<import('./editor.models').MeshCollider> {
        const generation = this.workspaceGeneration();
        const scope = await this.authoringScope(generation);
        const result = await this.native<unknown>('editor_bake_mesh_collider', {
            key, kind, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        if (!validCollider(result) || result.kind !== kind) throw new Error('Could not read the baked mesh collider.');
        if (this.workspaceGeneration() !== generation || this.snapshot()?.revision !== scope.revision ||
            this.snapshot()?.selection[0] !== key) throw new Error('The selected mesh changed during the collision bake.');
        return result;
    }

    async navigationFloorCells(clearanceHeight: number, clipObstacles = false): Promise<readonly SceneNavigationCell[]> {
        const generation = this.workspaceGeneration();
        const captured = this.snapshot();
        const requireFloorSelection = (revision: number) => {
            const current = this.snapshot();
            if (!captured || !current || this.workspaceGeneration() !== generation || captured.revision !== revision ||
                current.revision !== revision || current.active_scene_id !== captured.active_scene_id ||
                current.selection.length !== captured.selection.length ||
                current.selection.some((key, index) => key !== captured.selection[index])) {
                throw new Error('The floor selection changed while deriving navigation cells.');
            }
        };
        const scope = await this.authoringScope(generation);
        requireFloorSelection(scope.revision);
        const result = await this.native<unknown>('editor_navigation_floor_cells', {
            clearanceHeight, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            ...(clipObstacles ? {clipObstacles} : {}),
        });
        requireFloorSelection(scope.revision);
        const cellLimit = clipObstacles ? MAX_NAVIGATION_CELLS : 256;
        if (!Array.isArray(result) || result.length < 1 || result.length > cellLimit || !result.every(validNavigationCell)) {
            throw new Error('Could not read the derived navigation cells.');
        }
        return result;
    }

    exportWarmingReport(expectedGeneration: number): Promise<number | null> {
        return this.native<number | null>('editor_export_warming_report', {expectedGeneration});
    }

    warmScene(sceneId: SceneId | null, expectedRevision: number, expectedGeneration: number, expectedModeRevision: number): Promise<void> {
        return this.native<void>('editor_warm_scene', {
            sceneId,
            expectedRevision,
            expectedGeneration,
            expectedModeRevision
        });
    }

    async additiveScenes(generation: number): Promise<AdditiveEditorScenes> {
        const scope = await this.authoringScope(generation);
        const result = await this.native<AdditiveEditorScenes>('editor_get_additive_scenes', {
            expectedGeneration: scope.nativeGeneration,
        });
        this.requireGeneration(generation);
        return result;
    }

    async setAdditiveScene(sceneId: SceneId, visible: boolean, generation: number, revision: number): Promise<AdditiveEditorScenes> {
        const scope = await this.authoringScope(generation);
        return this.enqueue('editor_set_additive_scene', async () => {
            this.requireGeneration(generation);
            if (scope.revision !== revision || this.snapshotState()?.revision !== revision) {
                throw new Error('The active scene changed. Try updating the additive view again.');
            }
            const result = await this.native<AdditiveEditorScenes>('editor_set_additive_scene', {
                sceneId, visible, expectedGeneration: scope.nativeGeneration, expectedRevision: revision,
            });
            this.requireGeneration(generation);
            return result;
        }, false, generation);
    }

    switchScene(sceneId: SceneId, expectedGeneration?: number, expectedRevision?: number): Promise<EditorSnapshot> {
        return this.execute({type: 'switch_scene', scene_id: sceneId}, expectedGeneration, expectedRevision);
    }

    async playFromHere(
        worldId: SceneId, position: Vec3, headingRadians?: number,
        guard?: { readonly nativeGeneration: number; readonly expectedRevision: number },
    ): Promise<EditorSnapshot> {
        const generation = this.workspaceGeneration();
        const sceneId = this.snapshotState()?.active_scene_id;
        if (!sceneId) throw new Error('Open a scene before starting Play.');
        const scope = await this.authoringScope(generation);
        if (this.snapshotState()?.active_scene_id !== sceneId ||
            (guard && (guard.nativeGeneration !== scope.nativeGeneration || guard.expectedRevision !== scope.revision))) {
            throw new Error('The scene changed. Choose a new start point.');
        }
        return this.snapshotOperation('editor_play_from_here', {
            expectedGeneration: scope.nativeGeneration, sceneId, worldId, position, headingRadians,
        }, false, {expectedGeneration: generation, expectedRevision: scope.revision});
    }

    /** Serialize builder edits with normal editor commands and bind every request to its originating scene. */
    gameBuilder<T>(action: string, data: unknown): Promise<T> {
        return this.builderRequest('editor_game_builder', action, data);
    }

    worldBuilder<T>(action: string, data: unknown): Promise<T> {
        return this.builderRequest('editor_world_builder', action, data);
    }

    private async builderRequest<T>(operation: 'editor_game_builder' | 'editor_world_builder', action: string, data: unknown): Promise<T> {
        const snapshot = this.snapshot();
        const generation = this.workspaceGeneration();
        // Background readiness checks are fenced by the same revision and generation as edits.
        // They must not switch toolbar controls to busy between pointer down and click.
        const background = ['status', 'poll', 'project_plan', 'run_checks', 'poll_checks', 'cancel_checks'].includes(action);
        const scope = await (background ? this.readAuthoringScope(generation) : this.authoringScope(generation));
        const execute = async () => {
            this.requireGeneration(scope.workspaceGeneration);
            if (!snapshot || snapshot.mode !== 'edit' || snapshot.revision !== scope.revision ||
                this.snapshot()?.active_scene_id !== snapshot.active_scene_id ||
                this.snapshot()?.revision !== scope.revision || this.playing()) {
                throw new Error('The scene changed. Refresh ' + (operation === 'editor_game_builder' ? 'Game Builder' : 'World Builder') + ' and try again.');
            }
            const request = {action, data, expected_generation: scope.nativeGeneration, expected_revision: scope.revision};
            const result = await this.native<T>(operation, {request});
            this.requireGeneration(scope.workspaceGeneration);
            if (action === 'apply') {
                this.invalidateAssetCatalog();
                this.accept(result as EditorSnapshot);
                this.builderAppliedState.update(value => value + 1);
            }
            return result;
        };
        return background ? execute() : this.enqueue(operation, execute, action === 'apply', generation);
    }

    async previewWorldGrid(draft: WorldGridDraft): Promise<WorldGridReview> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const request = {...draft, expected_generation: scope.nativeGeneration, expected_revision: scope.revision};
        const preview = await this.native<WorldGridPreview>('editor_preview_world_grid', {request});
        this.requireGeneration(scope.workspaceGeneration);
        return {request, preview, workspaceGeneration: scope.workspaceGeneration};
    }

    createWorldGrid(review: WorldGridReview): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_create_world_grid', {request: review.request}, false, {
            expectedGeneration: review.workspaceGeneration, expectedRevision: review.request.expected_revision,
        });
    }

    async worldCanopies(worldId: SceneId): Promise<readonly WorldCanopyStatus[]> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const statuses = await this.native<readonly WorldCanopyStatus[]>('editor_world_canopy_status', {
            worldId, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return statuses;
    }

    async rebuildWorldCanopy(world: SceneId, cell: SceneId): Promise<EditorSnapshot> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const request = {world, cell, expected_revision: scope.revision, expected_generation: scope.nativeGeneration};
        return this.snapshotOperation('editor_rebuild_world_canopy', {request}, false, {
            expectedGeneration: scope.workspaceGeneration,
            expectedRevision: scope.revision,
        });
    }

    async previewWorldClear(draft: WorldTrailDraft): Promise<WorldClearReview> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const request: WorldClearRequest = {
            world: draft.world_id,
            points_xz: draft.points.map(([x, , z]) => [x, z]),
            width_metres: draft.width_metres + 2 * draft.foliage_clearance_metres,
            expected_generation: scope.nativeGeneration,
            expected_revision: scope.revision,
        };
        const preview = await this.native<WorldClearPreview>('editor_preview_world_clear', {request});
        this.requireGeneration(scope.workspaceGeneration);
        return {request, preview, workspaceGeneration: scope.workspaceGeneration};
    }

    applyWorldClear(review: WorldClearReview): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_apply_world_clear', {
            request: review.request, previewHash: review.preview.preview_hash,
        }, false, {
            expectedGeneration: review.workspaceGeneration,
            expectedRevision: review.request.expected_revision,
        });
    }

    async listWorldTrails(worldId: SceneId): Promise<readonly WorldTrail[]> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const result = await this.native<readonly WorldTrail[]>('editor_list_world_trails', {
            worldId, expectedGeneration: scope.nativeGeneration,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return result;
    }

    async previewWorldTrail(draft: WorldTrailDraft): Promise<WorldTrailReview> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const request = {...draft, expected_generation: scope.nativeGeneration, expected_revision: scope.revision};
        const preview = await this.native<WorldTrailPreview>('editor_preview_world_trail', {request});
        this.requireGeneration(scope.workspaceGeneration);
        return {request, preview, workspaceGeneration: scope.workspaceGeneration};
    }

    applyWorldTrail(review: WorldTrailReview): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_apply_world_trail', {
            request: review.request, previewHash: review.preview.preview_hash,
        }, false, {
            expectedGeneration: review.workspaceGeneration,
            expectedRevision: review.request.expected_revision,
        });
    }

    async previewFoliage(draft: FoliageDraft): Promise<FoliageReview> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const request = {...draft, expected_generation: scope.nativeGeneration, expected_revision: scope.revision};
        const preview = await this.native<FoliagePreview>('editor_preview_foliage', {request});
        this.requireGeneration(scope.workspaceGeneration);
        return {request, preview, workspaceGeneration: scope.workspaceGeneration};
    }

    applyFoliage(review: FoliageReview): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_apply_foliage', {
            request: review.request, previewHash: review.preview.preview_hash,
        }, false, {expectedGeneration: review.workspaceGeneration, expectedRevision: review.request.expected_revision});
    }

    createTerrainTile(request: TerrainEditScope & TerrainTileDraft, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_create_terrain_tile', request, workspaceGeneration);
    }

    commitTerrainStroke(request: TerrainCommitRequest, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_commit_terrain_stroke', request, workspaceGeneration);
    }

    previewWaterSurface(request: WaterSurfaceRequest, workspaceGeneration: number): Promise<WaterPreview> {
        return this.readSurfaceRequest('editor_preview_water_surface', {request}, workspaceGeneration, readWaterPreview);
    }

    previewWatershed(request: WatershedRequest, workspaceGeneration: number): Promise<WatershedPreview> {
        return this.readSurfaceRequest('editor_preview_watershed', {request}, workspaceGeneration, readWatershedPreview);
    }

    loadWaterRecipe(sceneId: SceneId, key: EntityKey, scope: WorkspaceAssetScope): Promise<WaterRecipe> {
        return this.readSurfaceRequest('editor_load_water_recipe', {
            sceneId, key, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        }, scope.workspaceGeneration, readWaterRecipe);
    }

    cancelWaterPreview(request: WaterPreviewControl, workspaceGeneration: number): Promise<void> {
        return this.readSurfaceRequest('editor_cancel_water_preview', {request}, workspaceGeneration, () => undefined);
    }

    cancelWatershed(request: CancelWatershedRequest, workspaceGeneration: number): Promise<void> {
        return this.readSurfaceRequest('editor_cancel_watershed', {request}, workspaceGeneration, () => undefined);
    }

    commitWaterSurface(request: WaterPreviewControl, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_commit_water_surface', request, workspaceGeneration);
    }

    commitWatershed(request: WaterPreviewControl, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_commit_watershed', request, workspaceGeneration);
    }

    publishBiomeRule(request: TerrainEditScope & {readonly rule: BiomeRule}, workspaceGeneration: number): Promise<BiomeRuleRevision> {
        return this.enqueue('editor_publish_biome_rule', async () => {
            const published = await this.readSurfaceRequest('editor_publish_biome_rule', {request}, workspaceGeneration, readBiomeRuleRevision);
            this.invalidateAssetCatalog();
            return published;
        }, false, workspaceGeneration);
    }

    loadBiomeRule(sceneId: SceneId, assetId: string, scope: WorkspaceAssetScope): Promise<BiomeRule> {
        return this.readSurfaceRequest('editor_load_biome_rule', {
            sceneId, assetId, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        }, scope.workspaceGeneration, readBiomeRule);
    }

    previewBiome(request: BiomePreviewRequest, workspaceGeneration: number): Promise<BiomePreview> {
        return this.readSurfaceRequest('editor_preview_biome', {request}, workspaceGeneration, readBiomePreview);
    }

    cancelBiome(request: BiomePreviewControl, workspaceGeneration: number): Promise<void> {
        return this.readSurfaceRequest('editor_cancel_biome', {request}, workspaceGeneration, () => undefined);
    }

    commitBiome(request: BiomePreviewControl, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_commit_biome', request, workspaceGeneration);
    }

    keepBiomeFoliage(request: KeepBiomeFoliageRequest, workspaceGeneration: number): Promise<EditorSnapshot> {
        return this.publishSurfaceEdit('editor_keep_biome_foliage', request, workspaceGeneration);
    }

    async bakeProbeGrid(request: ProbeGridBakeRequest, workspaceGeneration: number): Promise<ProbeGridBakeResult> {
        const result = await this.readSurfaceRequest('editor_bake_probe_grid', {request}, workspaceGeneration,
            response => readProbeGridBake(response, request));
        this.invalidateAssetCatalog();
        return result;
    }

    cancelProbeGrid(request: ProbeGridBakeScope, workspaceGeneration: number): Promise<boolean> {
        return this.readSurfaceRequest('editor_cancel_probe_grid', {request}, workspaceGeneration, readProbeGridCancel);
    }

    previewEnvironment(request: EnvironmentPreviewRequest, workspaceGeneration: number): Promise<EnvironmentPreview | null> {
        const operation = 'editor_preview_environment';
        return this.enqueue(operation, () => this.readSurfaceRequest(operation, {request}, workspaceGeneration,
            value => readEnvironmentPreview(value, request.phase_ticks)), false, workspaceGeneration);
    }

    armPlaytest(scope: WorkspaceAssetScope): Promise<void> {
        return this.enqueue('editor_playtest_arm', () => this.readSurfaceRequest('editor_playtest_arm', {
            expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        }, scope.workspaceGeneration, () => undefined), false, scope.workspaceGeneration);
    }

    exportPlaytest(scope: WorkspaceAssetScope): Promise<PlaytestRouteSummary | null> {
        return this.readSurfaceRequest('editor_playtest_export', {expectedGeneration: scope.nativeGeneration},
            scope.workspaceGeneration, readPlaytestSummary);
    }

    openPlaytestReplay(scope: WorkspaceAssetScope): Promise<boolean> {
        const operation = 'editor_playtest_open_replay';
        return this.enqueue(operation, async () => {
            const started = await this.readSurfaceRequest(operation, {
                expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            }, scope.workspaceGeneration, readPlaytestOpen);
            if (started !== true) return false;
            const snapshot = await this.native<EditorSnapshot>('editor_snapshot');
            this.requireGeneration(scope.workspaceGeneration);
            this.accept(snapshot);
            return true;
        }, false, scope.workspaceGeneration);
    }

    comparePlaytests(scope: WorkspaceAssetScope): Promise<PlaytestComparison | null> {
        return this.readSurfaceRequest('editor_playtest_compare', {expectedGeneration: scope.nativeGeneration},
            scope.workspaceGeneration, readPlaytestComparison);
    }

    async cancelPlaytest(scope: WorkspaceAssetScope): Promise<void> {
        const operation = 'editor_playtest_cancel';
        return this.enqueue(operation, async () => {
            await this.readSurfaceRequest(operation, {expectedGeneration: scope.nativeGeneration}, scope.workspaceGeneration, () => undefined);
            if (!this.playing()) return;
            const snapshot = await this.native<EditorSnapshot>('editor_snapshot');
            this.requireGeneration(scope.workspaceGeneration);
            this.accept(snapshot);
        }, false, scope.workspaceGeneration);
    }

    playtestStatus(scope: Pick<WorkspaceAssetScope, 'nativeGeneration' | 'workspaceGeneration'>): Promise<PlaytestStatus> {
        return this.readSurfaceRequest('editor_playtest_status', {expectedGeneration: scope.nativeGeneration},
            scope.workspaceGeneration, readPlaytestStatus);
    }

    private async readSurfaceRequest<T>(
        operation: string, args: Record<string, unknown>, workspaceGeneration: number, read: (value: unknown) => T,
    ): Promise<T> {
        this.requireGeneration(workspaceGeneration);
        const reply = await this.native<unknown>(operation, args);
        this.requireGeneration(workspaceGeneration);
        return read(reply);
    }

    private publishSurfaceEdit(
        operation: 'editor_create_terrain_tile' | 'editor_commit_terrain_stroke' | 'editor_commit_water_surface' | 'editor_commit_watershed' |
            'editor_commit_biome' | 'editor_keep_biome_foliage',
        request: TerrainEditScope, workspaceGeneration: number,
    ): Promise<EditorSnapshot> {
        return this.enqueue(operation, async () => {
            this.requireGeneration(workspaceGeneration);
            const snapshot = await this.native<EditorSnapshot>(operation, {request});
            this.requireGeneration(workspaceGeneration);
            this.invalidateAssetCatalog();
            return this.accept(snapshot);
        }, true, workspaceGeneration);
    }

    async searchProjectObjects(query: string): Promise<ProjectObjectSearch> {
        const scope = await this.authoringScope(this.workspaceGeneration());
        const result = await this.native<ProjectObjectSearch>('editor_search_project_objects', {
            query, expectedGeneration: scope.nativeGeneration,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return result;
    }

    authoringScope(workspaceGeneration: number): Promise<WorkspaceAssetScope> {
        return this.enqueue('editor_authoring_scope', () => this.readAuthoringScope(workspaceGeneration),
            false, workspaceGeneration);
    }

    private async readAuthoringScope(workspaceGeneration: number): Promise<WorkspaceAssetScope> {
        this.requireGeneration(workspaceGeneration);
        const scope = await this.native<{
            workspace_generation: number;
            revision: number
        }>('editor_authoring_scope');
        this.requireGeneration(workspaceGeneration);
        if (!Number.isSafeInteger(scope?.workspace_generation) || scope.workspace_generation < 1 ||
            !Number.isSafeInteger(scope.revision) || scope.revision < 0) {
            throw new Error('The editor returned an invalid authoring scope.');
        }
        return {workspaceGeneration, nativeGeneration: scope.workspace_generation, revision: scope.revision};
    }

    createGameplayModule(template: GameplayTemplate, scope: WorkspaceAssetScope): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_create_gameplay_module', {
            template, expectedGeneration: scope.nativeGeneration,
        }, true, {expectedGeneration: scope.workspaceGeneration, expectedRevision: scope.revision});
    }

    inspectGameplay(scope: WorkspaceAssetScope): Promise<GameplayInspection> {
        return this.readSurfaceRequest('editor_gameplay_inspect', {expectedGeneration: scope.nativeGeneration},
            scope.workspaceGeneration, readGameplayInspection);
    }

    createScene(path: string, scope: WorkspaceAssetScope): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_create_scene', {
            path,
            expectedGeneration: scope.nativeGeneration
        }, false, {
            expectedGeneration: scope.workspaceGeneration,
            expectedRevision: scope.revision,
        });
    }

    registerScene(path: string): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_register_scene', {path});
    }

    saveSceneAs(path: string): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_save_scene_as', {path});
    }

    saveProject(): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_save_project');
    }

    saveAll(): Promise<EditorSnapshot> {
        const generation = this.workspaceGeneration();
        if (!this.capabilities()?.document_recovery_supported) {
            return this.snapshotOperation('editor_save_all', {}, false, {expectedGeneration: generation});
        }
        return this.enqueue('editor_save_all_report', async () => {
            this.requireGeneration(generation);
            this.savedFilesState.set(null);
            const report = await this.native<{snapshot: EditorSnapshot; files: readonly SaveFileReport[]}>(
                'editor_save_all_report', {expectedRevision: this.revision()},
            );
            this.requireGeneration(generation);
            this.savedFilesState.set({generation, files: report.files});
            return this.accept(report.snapshot);
        }, true, generation);
    }

    clearSaveReport(): void {
        this.savedFilesState.set(null);
    }

    reviewDocumentRecovery(generation: number): Promise<RecoveryReview> {
        return this.enqueue('editor_review_document_recovery', () => {
            this.requireGeneration(generation);
            return this.native<RecoveryReview>('editor_review_document_recovery', {expectedRevision: this.revision()});
        }, false, generation);
    }

    applyDocumentRecovery(generation: number, review: RecoveryReview, restore: boolean): Promise<EditorSnapshot> {
        if (!review.offer) return Promise.reject(new Error('Review the recovery file again.'));
        return this.snapshotOperation('editor_apply_document_recovery', {
            expectedGeneration: review.workspace_generation,
            token: review.offer.token,
            restore,
        }, false, {expectedGeneration: generation, expectedRevision: review.revision});
    }

    checkpointDocuments(nativeGeneration: number): Promise<boolean> {
        return this.native<boolean>('editor_checkpoint_documents', {expectedGeneration: nativeGeneration});
    }

    prepareBuild(destination: string, expectedGeneration?: number, expectedRevision?: number): Promise<ProjectBuildPreparation> {
        return this.enqueue('editor_prepare_project_build', () => {
            this.requireGeneration(expectedGeneration);
            return this.native<ProjectBuildPreparation>('editor_prepare_project_build', {
                destination, expectedRevision: expectedRevision ?? this.revision(),
            });
        }, true, expectedGeneration);
    }

    /** Inputs are staged before compilation, which does not occupy the edit queue. */
    async finishBuild(buildId: number): Promise<ProjectBuildResult> {
        try {
            return await this.native<ProjectBuildResult>('editor_finish_project_build', {buildId});
        } catch (cause: unknown) {
            throw this.recordError('editor_finish_project_build', cause);
        }
    }

    async runBuild(expectedPath: string, freshProfile = false): Promise<BuildLaunchResult> {
        try {
            return await this.native<BuildLaunchResult>('editor_run_build', freshProfile ? {expectedPath, freshProfile} : {expectedPath});
        } catch (cause: unknown) {
            throw this.recordError('editor_run_build', cause);
        }
    }

    restoreWorkspace(): Promise<EditorSnapshot | null> {
        const current = this.snapshotState();
        if (current || !this.nativeAvailable) return Promise.resolve(current);
        return this.enqueue('editor_snapshot', async () => {
            // Project Setup may have populated the session while this read was queued.
            const known = this.snapshotState();
            if (known) return known;
            let retained: EditorSnapshot;
            try {
                retained = await this.native<EditorSnapshot>('editor_snapshot');
            } catch (cause: unknown) {
                // The existing native command reports a missing workspace as this error.
                if ((cause instanceof Error ? cause.message : cause) === 'Open a scene before using the editor') return null;
                throw cause;
            }
            return this.accept(retained, true);
        });
    }

    refresh(): Promise<EditorSnapshot> {
        return this.enqueue('editor_snapshot', async () =>
            this.accept(await this.native<EditorSnapshot>('editor_snapshot')),
        );
    }

    resumeChanges(): Promise<EditorSnapshot> {
        if (this.resumePending) return this.resumePending;
        const generation = this.workspaceGeneration();
        const result = this.enqueue('editor_changes', async () => {
            const previous = this.snapshotState();
            if (!previous) throw new Error('Open a project before catching up on changes.');
            const after = this.changesGeneration === generation ? this.changesCursor : 0;
            try {
                const page = readEditorChangePage(await this.native<unknown>('editor_changes', {cursor: after}), after);
                this.requireGeneration(generation);
                const snapshot = this.snapshotState() ?? previous;
                const reachedRevision = page.revisions.reduce((latest, revision) => Math.max(latest, revision), snapshot.revision);
                let accepted = snapshot;
                if (page.resyncRequired || reachedRevision > snapshot.revision) {
                    const current = await this.native<EditorSnapshot>('editor_snapshot');
                    this.requireGeneration(generation);
                    accepted = this.accept(current);
                }
                this.changesGeneration = generation;
                this.changesCursor = page.cursor;
                return accepted;
            } catch (cause) {
                this.requireGeneration(generation);
                this.changesGeneration = generation;
                this.changesCursor = 0;
                try {
                    const current = await this.native<EditorSnapshot>('editor_snapshot');
                    this.requireGeneration(generation);
                    return this.accept(current);
                } catch {
                    throw cause;
                }
            }
        }, false, generation);
        this.resumePending = result;
        const complete = () => {
            if (this.resumePending !== result) return;
            this.resumePending = null;
            const wake = this.deferredChangeWake;
            this.deferredChangeWake = null;
            if (wake && wake.generation === this.workspaceGeneration() && wake.cursor > this.changesCursor &&
                !this.destroyed && this.snapshotState()) {
                void this.resumeChanges().catch(() => undefined);
            }
        };
        void result.then(complete, complete);
        return result;
    }

    private watchChanges(): void {
        if (!this.transport.onChangeReady || !this.capabilities()?.resumable_changes ||
            this.startingChangeWatch || this.stopWatchingChanges || this.destroyed) return;
        this.startingChangeWatch = true;
        void this.transport.onChangeReady(cursor => {
            if (this.destroyed || !this.snapshot() || !Number.isSafeInteger(cursor) || cursor < 0) return;
            if (this.changesGeneration === this.workspaceGeneration() && cursor <= this.changesCursor) return;
            if (this.resumePending) {
                const generation = this.workspaceGeneration();
                const deferred = this.deferredChangeWake;
                if (deferred?.generation !== generation || cursor > deferred.cursor) this.deferredChangeWake = {generation, cursor};
                return;
            }
            void this.resumeChanges().catch(() => undefined);
        }).then(unsubscribe => {
            if (this.destroyed) {
                unsubscribe();
                return;
            }
            this.stopWatchingChanges = unsubscribe;
            if (this.snapshot()) void this.resumeChanges().catch(() => undefined);
        }).catch(() => undefined).finally(() => {
            this.startingChangeWatch = false;
        });
    }

    execute(
        command: EditorCommand,
        expectedGeneration?: number,
        expectedRevision?: number,
    ): Promise<EditorSnapshot> {
        const id = ++this.nextCommandId;
        const workspaceGeneration = expectedGeneration ?? this.workspaceGeneration();
        let sentRevision = expectedRevision ?? null;
        const requestOutcome = this.enqueue(
            'editor_execute_incremental',
            async () => {
                if (workspaceGeneration !== this.workspaceGeneration()) {
                    throw new Error('The workspace changed. Select the object or action again.');
                }

                const request: EditorCommandRequest = {
                    expected_revision: expectedRevision ?? this.revision(),
                    command,
                };
                sentRevision = request.expected_revision;
                const capabilities = await this.loadCapabilities();
                if (!capabilities.incremental_commands) {
                    try {
                        return this.accept(await this.native<EditorSnapshot>('editor_execute', {request}));
                    } catch (cause: unknown) {
                        throw this.recordError('editor_execute', cause);
                    }
                }
                const previous = this.snapshotState()!;
                const update = await this.native<unknown>('editor_execute_incremental', {request});
                const snapshot = applyEditorUpdate(previous, update);
                const cursor = editorReceiptCursor(update);
                if (cursor !== null) {
                    this.changesGeneration = this.workspaceGeneration();
                    this.changesCursor = cursor;
                }
                // applyEditorUpdate already validated the full reply or just the changed fields.
                return this.publishSnapshot(snapshot);
            },
            true,
            workspaceGeneration,
        );
        const record = (outcome: EditorCommandOutcome['outcome'], acceptedRevision: number | null) => {
            this.commandOutcomeState.update(previous => [...previous.slice(-(COMMAND_OUTCOME_LIMIT - 1)), {
                id, command: command.type, workspaceGeneration, expectedRevision: sentRevision, acceptedRevision, outcome,
            }]);
        };
        return requestOutcome.then(snapshot => {
            record('accepted', snapshot.revision);
            return snapshot;
        }, cause => {
            record('rejected', null);
            throw cause;
        });
    }

    reviewPlayTransforms(expectedGeneration: number, expectedRevision: number): Promise<PlayTransformReviewDto> {
        return this.native<PlayTransformReviewDto>('editor_review_play_transforms', {expectedGeneration, expectedRevision});
    }

    save(expectedGeneration?: number, expectedRevision?: number): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_save', {}, false, {expectedGeneration, expectedRevision});
    }

    reload(): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_reload', {policy: 'discard_unsaved'}, true);
    }

    closeDetachedPanel(label: string): Promise<void> {
        return this.native<void>('editor_close_detached_panel', {label});
    }

    async assetThumbnail(path: string, material = false, orbit?: readonly [number, number]): Promise<string | null> {
        if (!this.capabilities()?.asset_thumbnails || !this.snapshot()) return null;
        const generation = this.workspaceGeneration();
        // Local generations count Angular project replacements. Native generations
        // survive webview reloads, so obtain the host identity independently.
        const scope = await this.native<{workspace_generation: number}>('editor_authoring_scope');
        if (this.destroyed || generation !== this.workspaceGeneration()) return null;
        const image = await this.native<string | null>('editor_asset_thumbnail', {
            path, material, expectedGeneration: scope.workspace_generation, ...(orbit && {orbit}),
        });
        return !this.destroyed && generation === this.workspaceGeneration() && image?.startsWith('data:image/png;base64,')
            ? image : null;
    }

    scanScene(expectedGeneration: number, expectedRevision: number): Promise<import('./editor.models').SceneScan> {
        return this.native('editor_scan_scene', {expectedGeneration, expectedRevision});
    }

    assets(refresh = false): Promise<readonly ModelAsset[]> {
        const cached = this.assetsState();
        if (cached && !refresh && !this.assetCatalogStale) return Promise.resolve(cached);
        const generation = this.workspaceGeneration();
        if (this.assetRequest?.generation === generation) return this.assetRequest.promise;
        const current = () => !this.destroyed && this.workspaceGeneration() === generation &&
            this.assetRequest?.promise === promise;
        // Discovery reads the asset root. Keep it independent of the document command queue.
        const promise: Promise<readonly ModelAsset[]> = this.native<readonly (ModelAsset | ProjectAssetFile)[]>('editor_assets')
            .then(catalogue => {
                const models: ModelAsset[] = [];
                const files: ProjectAssetFile[] = [];
                for (const asset of catalogue) {
                    if (isModelCatalogueAsset(asset)) models.push(asset);
                    else files.push(asset);
                }
                if (current()) {
                    this.assetsState.set(models);
                    this.catalogueFilesState.set(files);
                    this.assetCatalogStale = false;
                }
                return models;
            })
            .catch((cause: unknown) => {
                throw current() ? this.recordError('editor_assets', cause) : cause;
            })
            .finally(() => {
                if (this.assetRequest?.promise === promise) this.assetRequest = null;
            });
        this.assetRequest = {generation, promise};
        return promise;
    }

    listInputActions(scope: InputActionsScope): Promise<readonly InputActionsAsset[]> {
        return this.readWorkspaceAssetCatalog('editor_list_input_actions', scope, readInputActionsCatalog);
    }

    openInputActions(assetId: string, scope: InputActionsScope): Promise<InputActionsDocument> {
        return this.workspaceAssetOperation('editor_open_input_actions', {assetId}, scope, readInputActionsDocument);
    }

    saveInputActions(
        destination: string, map: InputActionMap, capture: InputActionsCapture | null, scope: InputActionsScope,
    ): Promise<InputActionsDocument> {
        return this.workspaceAssetOperation('editor_save_input_actions', {
            destination,
            map,
            capture
        }, scope, readInputActionsDocument).then(asset => {
            this.invalidateAssetCatalog();
            return asset;
        });
    }

    moveInputActions(destination: string, capture: InputActionsCapture, scope: InputActionsScope): Promise<InputActionsAsset> {
        return this.workspaceAssetOperation('editor_move_input_actions', {
            destination,
            capture
        }, scope, readInputActionsAsset).then(asset => {
            this.invalidateAssetCatalog();
            return asset;
        });
    }

    listAnimators(scope: WorkspaceAssetScope): Promise<readonly AnimatorAsset[]> {
        return this.readWorkspaceAssetCatalog('editor_list_animators', scope, readAnimatorCatalog);
    }

    openAnimator(assetId: string, scope: WorkspaceAssetScope): Promise<AnimatorDocument> {
        return this.workspaceAssetOperation('editor_open_animator', {assetId}, scope, readAnimatorDocument);
    }

    saveAnimator(
        destination: string, graph: AnimatorGraph, capture: AnimatorAssetCapture | null, scope: WorkspaceAssetScope,
    ): Promise<AnimatorDocument> {
        return this.workspaceAssetOperation('editor_save_animator', {
            destination,
            graph,
            capture
        }, scope, readAnimatorDocument).then(asset => {
            this.invalidateAssetCatalog();
            return asset;
        });
    }

    validateAnimatorActor(entityKey: EntityKey, scope: WorkspaceAssetScope): Promise<AnimatorActorValidation> {
        return this.workspaceAssetOperation('editor_validate_animator_actor', {entityKey}, scope, readAnimatorValidation);
    }

    listMaterials(scope: WorkspaceAssetScope): Promise<readonly MaterialAsset[]> {
        return this.readWorkspaceAssetCatalog('editor_list_materials', scope, readMaterialCatalog);
    }

    openMaterial(assetId: string, scope: WorkspaceAssetScope): Promise<MaterialRecord> {
        return this.workspaceAssetOperation('editor_load_material', {assetId}, scope, readMaterialRecord);
    }

    migrateShaderGraph(graph: NonNullable<MaterialOverride['source_graph']>, generation: number): Promise<ShaderGraph> {
        return this.readSurfaceRequest('editor_migrate_shader_graph', {graph}, generation, readShaderGraph);
    }

    previewMaterialEffect(definition: MaterialDefinition, seconds: number, generation: number): Promise<MaterialEffectPreview> {
        return this.readSurfaceRequest('editor_preview_material_effect', {
            source: JSON.stringify(definition), seconds,
        }, generation, readMaterialEffectPreview);
    }

    saveMaterial(
        path: string | null, definition: MaterialDefinition, existing: MaterialAsset | null, scope: WorkspaceAssetScope,
    ): Promise<MaterialRecord> {
        const operation = 'editor_save_material';
        return this.enqueue(operation, async () => {
            const record = await this.readSurfaceRequest(operation, {
                path, definition, assetId: existing?.id ?? null, expectedFingerprint: existing?.fingerprint ?? null,
                expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            }, scope.workspaceGeneration, readMaterialRecord);
            this.invalidateAssetCatalog();
            // Publishing can advance the revision even when the mesh assignment is still a draft.
            try {
                const snapshot = await this.native<EditorSnapshot>('editor_snapshot');
                this.requireGeneration(scope.workspaceGeneration);
                this.accept(snapshot);
            } catch (cause) {
                throw new Error('Material saved. Reload the scene before applying mesh changes.', {cause});
            }
            return record;
        }, false, scope.workspaceGeneration);
    }

    listUiDocuments(scope: WorkspaceAssetScope): Promise<readonly UiDocumentAsset[]> {
        return this.readWorkspaceAssetCatalog('editor_list_ui_documents', scope, readUiCatalog);
    }

    openUiDocument(assetId: string, scope: WorkspaceAssetScope): Promise<UiDocumentRecord> {
        return this.workspaceAssetOperation('editor_load_ui_document', {assetId}, scope, readUiRecord);
    }

    saveUiDocument(
        path: string | null, document: UiDocument, existing: UiDocumentAsset | null, scope: WorkspaceAssetScope,
    ): Promise<UiDocumentRecord> {
        return this.workspaceAssetOperation('editor_save_ui_document', {
            path, document, assetId: existing?.id ?? null, expectedFingerprint: existing?.fingerprint ?? null,
        }, scope, readUiRecord).then(record => {
            this.invalidateAssetCatalog();
            return record;
        });
    }

    assignGameHud(assetId: string | null, slot: UiSlot, scope: WorkspaceAssetScope): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_assign_game_hud', {
            assetId, slot, expectedGeneration: scope.nativeGeneration,
        }, false, {expectedGeneration: scope.workspaceGeneration, expectedRevision: scope.revision});
    }

    async previewUiDocument(document: UiDocument, width: number, height: number): Promise<readonly UiWidgetPreview[]> {
        return readUiPreview(await this.native<unknown>('editor_preview_ui_document', {document, width, height}));
    }

    listControlGraphs(scope: WorkspaceAssetScope): Promise<readonly ControlGraphAsset[]> {
        return this.readWorkspaceAssetCatalog('editor_list_control_graphs', scope, readControlGraphCatalog);
    }

    openControlGraph(assetId: string, scope: WorkspaceAssetScope): Promise<ControlGraphDocument> {
        return this.workspaceAssetOperation('editor_open_control_graph', {assetId}, scope, readControlGraphDocument);
    }

    saveControlGraph(
        destination: string, graph: ControlGraph, capture: ControlGraphCapture | null, scope: WorkspaceAssetScope,
    ): Promise<ControlGraphDocument> {
        return this.workspaceAssetOperation('editor_save_control_graph', {
            destination,
            graph,
            capture
        }, scope, readControlGraphDocument).then(asset => {
            this.invalidateAssetCatalog();
            return asset;
        });
    }

    async probeControlsGraph(
        graph: ControlGraph, actions: readonly ControlActionSample[], pin: ControlGraphCapture | null,
        entityKey: EntityKey | null, scope: WorkspaceAssetScope,
    ): Promise<ControlGraphProbe> {
        this.requireGeneration(scope.workspaceGeneration);
        const result = await this.native<unknown>('editor_probe_controls_graph', {
            graph, actions, assetId: pin?.id ?? null, fingerprint: pin?.fingerprint ?? null, entityKey,
            expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return readControlGraphProbe(result);
    }

    private async readWorkspaceAssetCatalog<T>(
        operation: string, scope: WorkspaceAssetScope, read: (value: unknown) => T,
    ): Promise<T> {
        this.requireGeneration(scope.workspaceGeneration);
        const entries = await this.native<unknown>(operation, {
            expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return read(entries);
    }

    private workspaceAssetOperation<T>(
        operation: string, args: Record<string, unknown>, scope: WorkspaceAssetScope, read: (value: unknown) => T,
    ): Promise<T> {
        return this.enqueue(operation, async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const response = await this.native<unknown>(operation, {
                ...args, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            });
            this.requireGeneration(scope.workspaceGeneration);
            return read(response);
        }, false, scope.workspaceGeneration);
    }

    importModel(
        path: string, position: Vec3, expectedGeneration?: number, expectedRevision?: number,
        target?: {readonly nativeGeneration: number; readonly sceneId: SceneId},
    ): Promise<EditorSnapshot> {
        const args = target
            ? {path, position, expectedGeneration: target.nativeGeneration, expectedScene: target.sceneId}
            : {path, position};
        return this.snapshotOperation('editor_import_model', args, false, {expectedGeneration, expectedRevision});
    }

    chooseExternalGlb(scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>): Promise<string | null> {
        return this.chooseExternalAssetSource('editor_choose_external_glb', scope);
    }

    async chooseExternalGlbPack(scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>): Promise<readonly string[] | null> {
        return readGlbPackFiles(await this.chooseExternalAssetSource<unknown>('editor_choose_external_glb_pack', scope));
    }

    reviewExternalGlbPack(preset: GlbPackPreset, scope: WorkspaceAssetScope): Promise<GlbPackReview> {
        return this.workspaceAssetOperation('editor_review_external_glb_pack', {preset}, scope, readGlbPackReview);
    }

    importExternalGlbPack(reviewId: string, scope: WorkspaceAssetScope): Promise<GlbPackImportResult> {
        return this.mutateAsset<GlbPackImportResult>('editor_import_external_glb_pack', {reviewId}, scope);
    }

    reviewGlbReimports(scope: WorkspaceAssetScope, retryId?: string): Promise<GlbReimportReview> {
        return this.workspaceAssetOperation('editor_review_glb_reimports', retryId ? {retryId} : {}, scope, readGlbReimportReview);
    }

    applyGlbReimports(reviewId: string, scope: WorkspaceAssetScope): Promise<GlbReimportResult> {
        const operation = 'editor_apply_glb_reimports';
        return this.enqueue(operation, async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const result = await this.native<GlbReimportResult>(operation, {
                reviewId, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            });
            this.requireGeneration(scope.workspaceGeneration);
            if (result.snapshot.revision >= (this.snapshotState()?.revision ?? 0)) this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result;
        }, false, scope.workspaceGeneration);
    }

    chooseExternalWav(scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>): Promise<string | null> {
        return this.chooseExternalAssetSource('editor_choose_external_wav', scope);
    }

    chooseExternalSkyPng(scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>): Promise<string | null> {
        return this.chooseExternalAssetSource('editor_choose_external_sky_png', scope);
    }

    chooseParticlePng(scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>): Promise<string | null> {
        return this.chooseExternalAssetSource('editor_choose_particle_png', scope);
    }

    private async chooseExternalAssetSource<T = string>(
        operation: 'editor_choose_external_glb' | 'editor_choose_external_glb_pack' | 'editor_choose_external_wav' |
            'editor_choose_external_sky_png' | 'editor_choose_particle_png',
        scope: Pick<WorkspaceAssetScope, 'workspaceGeneration' | 'nativeGeneration'>,
    ): Promise<T | null> {
        const generation = scope.workspaceGeneration;
        this.requireGeneration(generation);
        const current = () => !this.destroyed && generation === this.workspaceGeneration();
        try {
            const source = await this.native<T | null>(operation, {expectedGeneration: scope.nativeGeneration});
            return current() ? source : null;
        } catch (cause) {
            if (!current()) throw this.clientError(operation, cause);
            throw this.recordError(operation, cause);
        }
    }

    async audioClipDetails(
        assetId: string, expectedGeneration: number, expectedRevision: number, nativeGeneration: number | null,
    ): Promise<AudioClipDetails> {
        this.requireGeneration(expectedGeneration);
        const response = await this.native<unknown>('editor_audio_clip_info', {
            assetId, expectedRevision, expectedGeneration: nativeGeneration,
        });
        this.requireGeneration(expectedGeneration);
        return readAudioClipDetails(response);
    }

    async listSkyPanoramas(scope: SkyPanoramaScope): Promise<readonly SkyPanoramaAsset[]> {
        this.requireGeneration(scope.workspaceGeneration);
        const result = await this.native<unknown>('editor_list_sky_panoramas', {
            expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return readSkyPanoramas(result);
    }

    importSkyPanorama(sourcePath: string, destinationPath: string, scope: SkyPanoramaScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_import_sky_panorama', {sourcePath, destinationPath}, scope);
    }

    feedbackCues(expectedGeneration: number): Promise<FeedbackCueDraft> {
        return this.enqueue('editor_feedback_cues_read', async () => {
            this.requireGeneration(expectedGeneration);
            const draft = await this.native<unknown>('editor_feedback_cues_read');
            this.requireGeneration(expectedGeneration);
            return readFeedbackCueDraft(draft);
        }, false, expectedGeneration);
    }

    async importFeedbackCue(
        workspaceGeneration: number, slug: string, expectedGeneration: number,
    ): Promise<string | null> {
        this.requireGeneration(expectedGeneration);
        const result = await this.native<unknown>('editor_feedback_cue_import', {workspaceGeneration, slug});
        this.requireGeneration(expectedGeneration);
        if (result !== null && !validCuePath(result)) {
            throw new Error('The editor returned an invalid imported feedback cue path.');
        }
        return result;
    }

    applyFeedbackCues(
        workspaceGeneration: number, expectedDigest: string | null, cues: readonly FeedbackCueAssignment[],
        expectedGeneration: number, mix: FeedbackBusMix,
    ): Promise<FeedbackCueDraft> {
        const operation = 'editor_feedback_cues_apply';
        return this.enqueue(operation, async () => {
            this.requireGeneration(expectedGeneration);
            const result = await this.native<unknown>(operation, {workspaceGeneration, expectedDigest, cues, mix});
            this.requireGeneration(expectedGeneration);
            return readFeedbackCueDraft(result);
        }, false, expectedGeneration);
    }

    async auditionAudioSource(
        scope: import('./audio-source.models').AudioAuditionScope, componentId: string, requestId: number,
    ): Promise<unknown> {
        this.requireGeneration(scope.generation);
        return this.native('editor_audio_source_audition', {
            target: {...scope.owner, component_id: componentId}, expectedGeneration: scope.nativeGeneration,
            expectedRevision: scope.revision, requestId,
        });
    }

    stopAudioSourceAudition(token: string): Promise<void> {
        return this.native('editor_audio_source_audition_stop', {token});
    }

    async previewFeedbackCue(
        workspaceGeneration: number, relativePath: string, expectedGeneration: number,
    ): Promise<unknown> {
        this.requireGeneration(expectedGeneration);
        const bytes = await this.native<unknown>('editor_feedback_cue_preview', {workspaceGeneration, relativePath});
        this.requireGeneration(expectedGeneration);
        return bytes;
    }
    ensurePrimitive(kind: PrimitiveKind, scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_ensure_primitive', {kind}, scope);
    }

    importExternalGlb(sourcePath: string, destinationPath: string, scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_import_external_glb', {sourcePath, destinationPath}, scope);
    }

    importExternalWav(sourcePath: string, destinationPath: string, scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_import_external_wav', {sourcePath, destinationPath}, scope);
    }

    importParticleSprite(sourcePath: string, destinationPath: string, scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_import_particle_sprite', {sourcePath, destinationPath}, scope);
    }

    async openRustScript(assetId: string, scope: WorkspaceAssetScope): Promise<import('./editor.models').RustScriptDocument> {
        this.requireGeneration(scope.workspaceGeneration);
        const document = await this.native<import('./editor.models').RustScriptDocument>('editor_open_rust_script', {
            assetId, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(scope.workspaceGeneration);
        return document;
    }

    async checkRustScript(destinationPath: string, source: string,
                          scope: WorkspaceAssetScope): Promise<import('./editor.models').RustScriptCheckResult> {
        const operation = 'editor_check_rust_script';
        this.requireGeneration(scope.workspaceGeneration);
        const result = await this.native<unknown>(operation, {
            destinationPath, source, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        }).catch((cause: unknown) => { throw this.clientError(operation, cause); });
        this.requireGeneration(scope.workspaceGeneration);
        if (typeof result !== 'object' || !result || !('elapsed_ms' in result) || !('wasm_bytes' in result) ||
            typeof result.elapsed_ms !== 'number' || !Number.isSafeInteger(result.elapsed_ms) || result.elapsed_ms < 0 ||
            typeof result.wasm_bytes !== 'number' || !Number.isSafeInteger(result.wasm_bytes) || result.wasm_bytes <= 0) {
            throw new EditorClientError('backend', operation, 'The native script check returned an invalid result.');
        }
        return {elapsed_ms: result.elapsed_ms, wasm_bytes: result.wasm_bytes};
    }

    async openRustScriptInRustRover(assetId: string, generation: number): Promise<void> {
        const scope = await this.authoringScope(generation);
        await this.native<void>('editor_open_rust_script_in_rustrover', {
            assetId, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
        });
        this.requireGeneration(generation);
    }

    saveRustScript(destinationPath: string, source: string, replacement: { id: string; fingerprint: string } | null,
                   scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_save_rust_script', {
            destinationPath, source,
            replacementId: replacement?.id ?? null, expectedFingerprint: replacement?.fingerprint ?? null
        }, scope);
    }

    async particleSprite(assetId: string, generation: number, revision: number): Promise<Blob> {
        const scope = await this.authoringScope(generation);
        if (scope.revision !== revision) throw new Error('Particle sprite belongs to a different scene revision.');
        const bytes = await this.native<ArrayBuffer>('editor_particle_sprite', {
            assetId, expectedGeneration: scope.nativeGeneration, expectedRevision: revision,
        });
        this.requireGeneration(generation);
        if (!(bytes instanceof ArrayBuffer) || bytes.byteLength < 8 || bytes.byteLength > 4 * 1024 * 1024) {
            throw new Error('The Editor returned an invalid particle sprite.');
        }
        return new Blob([bytes], {type: 'image/png'});
    }

    reimportAsset(
        assetId: string, expectedFingerprint: string, sourcePath: string, scope: WorkspaceAssetScope,
    ): Promise<AssetOperation> {
        return this.mutateAsset('editor_reimport_asset', {assetId, expectedFingerprint, sourcePath}, scope);
    }

    moveAsset(assetId: string, destinationPath: string, scope: WorkspaceAssetScope): Promise<AssetOperation> {
        return this.mutateAsset('editor_move_asset', {assetId, destinationPath}, scope);
    }

    private mutateAsset<T extends Pick<AssetOperation, 'snapshot'> = AssetOperation>(
        operation: string, args: Record<string, unknown>, scope: WorkspaceAssetScope,
    ): Promise<T> {
        return this.enqueue(operation, async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const result = await this.native<T>(operation, {
                ...args, expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            });
            this.requireGeneration(scope.workspaceGeneration);
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result;
        }, true, scope.workspaceGeneration);
    }

    exportPrefab(): Promise<Prefab> {
        return this.enqueue('editor_export_prefab', () => this.native<Prefab>('editor_export_prefab'));
    }

    instantiatePrefab(prefab: Prefab, position: Vec3): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_instantiate_prefab', {prefab, position});
    }

    savePrefab(path: string, expectedGeneration?: number, expectedRevision?: number): Promise<{ readonly path: string }> {
        return this.enqueue(
            'editor_save_prefab',
            async () => {
                this.requireGeneration(expectedGeneration);
                const result = await this.native<{ readonly path: string }>('editor_save_prefab', {
                    path,
                    expectedRevision: expectedRevision ?? this.revision(),
                });
                this.invalidateAssetCatalog();
                return result;
            },
            true,
            expectedGeneration,
        );
    }

    loadPrefab(path: string, position: Vec3, expectedGeneration?: number, expectedRevision?: number): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_load_prefab', {path, position}, false, {expectedGeneration, expectedRevision});
    }

    openPrefabSource(path: string, expectedGeneration?: number, expectedRevision?: number): Promise<PrefabSourceDraft> {
        return this.prefabDraftOperation('editor_prefab_source_open', {path}, expectedGeneration, expectedRevision);
    }

    createPrefabVariant(
        baseAssetId: string, expectedBaseFingerprint: string, destinationPath: string, scope: WorkspaceAssetScope,
    ): Promise<PrefabSourceSave> {
        const operation = 'editor_create_prefab_variant';
        return this.enqueue(operation, async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const result = await this.native<PrefabSourceSave>(operation, {
                baseAssetId, expectedBaseFingerprint, destinationPath,
                expectedGeneration: scope.nativeGeneration, expectedRevision: scope.revision,
            });
            this.requireGeneration(scope.workspaceGeneration);
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result;
        }, true, scope.workspaceGeneration);
    }

    createLinkedPrefabSource(
        path: string, referenceSlots: Readonly<Record<string, string>>, expectedGeneration?: number,
        expectedRevision?: number, pivot?: EntityKey,
    ): Promise<PrefabSourceDraft> {
        return this.enqueue('editor_create_linked_prefab_source', async () => {
            this.requireGeneration(expectedGeneration);
            const draft = await this.native<PrefabSourceDraft>('editor_create_linked_prefab_source', {
                path, referenceSlots, expectedRevision: expectedRevision ?? this.revision(),
                ...(pivot === undefined ? {} : {pivot}),
            });
            this.invalidateAssetCatalog();
            return draft;
        }, true, expectedGeneration);
    }

    validatePrefabSource(draftId: string, prefab: PrefabSourceDocument, expectedGeneration?: number, expectedRevision?: number): Promise<PrefabSourceValidation> {
        return this.prefabDraftOperation('editor_prefab_source_validate', {draftId, prefab}, expectedGeneration, expectedRevision);
    }

    savePrefabSource(draftId: string, prefab: PrefabSourceDocument, expectedGeneration?: number, expectedRevision?: number): Promise<PrefabSourceSave> {
        return this.enqueue('editor_prefab_source_save', async () => {
            this.requireGeneration(expectedGeneration);
            const result = await this.native<PrefabSourceSave>('editor_prefab_source_save', {draftId, prefab, expectedRevision: expectedRevision ?? this.revision()});
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result;
        }, true, expectedGeneration);
    }

    closePrefabSource(draftId: string): Promise<void> {
        return this.native<void>('editor_prefab_source_close', {draftId});
    }

    editPropDraft(
        draftId: string, expectedDraftRevision: number,
        edit: import('./linked-prefabs.models').PropDraftEdit, expectedGeneration: number,
    ): Promise<PrefabSourceDraft> {
        return this.enqueue('editor_prop_draft_edit', async () => {
            this.requireGeneration(expectedGeneration);
            return this.native<PrefabSourceDraft>('editor_prop_draft_edit', {draftId, expectedDraftRevision, edit});
        }, false, expectedGeneration);
    }

    savePropDraft(draftId: string, expectedDraftRevision: number, expectedGeneration: number): Promise<PrefabSourceDraft> {
        return this.enqueue('editor_prop_draft_save', async () => {
            this.requireGeneration(expectedGeneration);
            const result = await this.native<PrefabSourceSave>('editor_prop_draft_save', {draftId, expectedDraftRevision});
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result.draft;
        }, false, expectedGeneration);
    }

    reviewNestedProp(assetId: string, fingerprint: string, nativeGeneration: number, expectedGeneration: number): Promise<import('./linked-prefabs.models').NestedPropSource> {
        return this.enqueue('editor_prop_nested_source', async () => {
            this.requireGeneration(expectedGeneration);
            return this.native<import('./linked-prefabs.models').NestedPropSource>('editor_prop_nested_source', {
                assetId, fingerprint, expectedGeneration: nativeGeneration,
            });
        }, false, expectedGeneration);
    }

    addNestedProp(
        draftId: string, expectedDraftRevision: number, placement: import('./linked-prefabs.models').NestedPropPlacementRequest,
        expectedGeneration: number,
    ): Promise<PrefabSourceDraft> {
        return this.enqueue('editor_prop_draft_add_nested', async () => {
            this.requireGeneration(expectedGeneration);
            return this.native<PrefabSourceDraft>('editor_prop_draft_add_nested', {draftId, expectedDraftRevision, placement});
        }, false, expectedGeneration);
    }

    refreshNestedProp(
        draftId: string, expectedDraftRevision: number, placementId: string, fingerprint: string, expectedGeneration: number,
    ): Promise<PrefabSourceDraft> {
        return this.enqueue('editor_prop_draft_refresh_nested', async () => {
            this.requireGeneration(expectedGeneration);
            return this.native<PrefabSourceDraft>('editor_prop_draft_refresh_nested', {
                draftId, expectedDraftRevision, placementId, fingerprint,
            });
        }, false, expectedGeneration);
    }

    linkedPrefabStatus(rootKey: string, expectedGeneration?: number, expectedRevision?: number): Promise<LinkedPrefabStatus | null> {
        return this.queue.then(async () => {
            this.requireGeneration(expectedGeneration);
            const result = await this.native<LinkedPrefabStatus | null>('editor_linked_prefab_status', {rootKey, expectedRevision: expectedRevision ?? this.revision()});
            this.requireGeneration(expectedGeneration);
            return result;
        });
    }

    inspectLinkedPropAddress(key: EntityKey, scope: WorkspaceAssetScope): Promise<LinkedPropAddress | null> {
        return this.queue.then(async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const response = await this.native<unknown>('editor_linked_prefab_status', {
                rootKey: key, addressOnly: true, expectedRevision: scope.revision, expectedGeneration: scope.nativeGeneration,
            });
            this.requireGeneration(scope.workspaceGeneration);
            return readLinkedPropAddress(response);
        });
    }

    instantiateLinkedPrefab(path: string, draftId: string, position: Vec3, bindings: Readonly<Record<string, string>>, expectedGeneration?: number, expectedRevision?: number): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_instantiate_linked_prefab', {path, draftId, position, bindings}, false, {expectedGeneration, expectedRevision});
    }

    updateLinkedPrefab(rootKey: string, draftId: string, resolution: 'reject' | 'keep_local' | 'use_source', bindings: Readonly<Record<string, string>> | null,
        expectedGeneration?: number, expectedRevision?: number): Promise<EditorSnapshot> {
        return this.snapshotOperation('editor_update_linked_prefab', {rootKey, draftId, resolution, bindings}, false, {expectedGeneration, expectedRevision});
    }

    reviewLinkedPropOverrides(
        rootKey: EntityKey, draftId: string, bindings: Readonly<Record<string, EntityKey>>,
        expectedGeneration: number, expectedRevision: number,
    ): Promise<readonly LinkedPrefabOverrideReview[]> {
        return this.prefabDraftOperation(
            'editor_review_linked_prop_overrides', {rootKey, draftId, bindings}, expectedGeneration, expectedRevision,
        );
    }

    updateLinkedPropReviewed(
        rootKey: EntityKey, draftId: string, bindings: Readonly<Record<string, EntityKey>>,
        resolutions: readonly LinkedPrefabOverrideResolution[], expectedGeneration: number, expectedRevision: number,
    ): Promise<EditorSnapshot> {
        return this.snapshotOperation(
            'editor_update_linked_prop_reviewed', {rootKey, draftId, bindings, resolutions},
            false, {expectedGeneration, expectedRevision},
        );
    }

    reviewLinkedPropRecovery(
        rootKey: EntityKey, path: string, draftId: string, expectedGeneration: number, expectedRevision: number,
    ): Promise<LinkedPrefabRecoveryReview> {
        return this.prefabDraftOperation(
            'editor_review_linked_prop_recovery', {rootKey, path, draftId}, expectedGeneration, expectedRevision,
        );
    }

    recoverLinkedProp(
        rootKey: EntityKey, path: string, draftId: string, expectedGeneration: number, expectedRevision: number,
    ): Promise<EditorSnapshot> {
        return this.snapshotOperation(
            'editor_recover_linked_prop', {rootKey, path, draftId}, false, {expectedGeneration, expectedRevision},
        );
    }

    applyLinkedPropOverride(
        rootKey: EntityKey, draftId: string, address: PropAddress, property: LinkedPrefabProperty,
        expectedGeneration: number, expectedRevision: number,
    ): Promise<PrefabSourceSave> {
        return this.enqueue('editor_apply_linked_prop_override', async () => {
            this.requireGeneration(expectedGeneration);
            const result = await this.native<PrefabSourceSave>('editor_apply_linked_prop_override', {
                rootKey, draftId, address, property, expectedRevision,
            });
            this.requireGeneration(expectedGeneration);
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            return result;
        }, true, expectedGeneration);
    }

    private prefabDraftOperation<T>(operation: string, args: Record<string, unknown>, expectedGeneration?: number, expectedRevision?: number): Promise<T> {
        return this.enqueue(operation, () => {
            this.requireGeneration(expectedGeneration);
            return this.native<T>(operation, {...args, expectedRevision: expectedRevision ?? this.revision()});
        }, false, expectedGeneration);
    }

    queryCollisions(): Promise<CollisionSnapshot> {
        return this.enqueue('editor_collisions', async () => {
            const result = await this.native<CollisionSnapshot>('editor_collisions');
            this.collisionsState.set(result);
            return result;
        });
    }

    async inspectRuntime(offset = 0, limit = 32): Promise<RuntimeInspection> {
        if (!Number.isSafeInteger(offset) || offset < 0 || !Number.isSafeInteger(limit) || limit < 1 || limit > 128) {
            throw new Error('Choose a runtime page with a nonnegative offset and 1–128 entities.');
        }
        return readRuntimeInspection(await this.native<unknown>('editor_runtime_inspect', {offset, limit}), limit);
    }

    inspectAnimation(
        assetId: string,
        expectedGeneration: number,
        expectedRevision: number,
    ): Promise<AnimationReview> {
        return this.enqueue(
            'editor_animation_metadata',
            async () => {
                this.requireGeneration(expectedGeneration);
                const result = readAnimationReview(
                    await this.native<unknown>('editor_animation_metadata', { assetId, expectedRevision }),
                );
                this.requireGeneration(expectedGeneration);
                if (result.revision !== expectedRevision)
                    throw new Error('Animation review belongs to a different scene revision.');
                return result;
            },
            false,
            expectedGeneration,
        );
    }

    listAuthoredClips(generation: number): Promise<readonly ClipAssetIndex[]> {
        return this.enqueue('editor_animation_clips', async () => {
            this.requireGeneration(generation);
            const clips = await this.native<readonly ClipAssetIndex[]>('editor_animation_clips');
            this.requireGeneration(generation);
            return clips;
        }, false, generation);
    }

    openAuthoredClip(assetId: string, generation: number): Promise<ClipAssetDocument> {
        return this.enqueue('editor_open_authored_clip', async () => {
            this.requireGeneration(generation);
            const document = await this.native<ClipAssetDocument>('editor_open_authored_clip', {assetId});
            this.requireGeneration(generation);
            validateClipKeys(document.clip);
            return document;
        }, false, generation);
    }

    saveAuthoredClip(
        path: string, clip: AuthoredClip, replacement: ClipAssetVersion | null,
        scope: WorkspaceAssetScope,
    ): Promise<ClipAssetDocument> {
        return this.enqueue('editor_save_authored_clip', async () => {
            this.requireGeneration(scope.workspaceGeneration);
            const result = await this.native<ClipAssetSave>('editor_save_authored_clip', {
                path, clip, replacement, expectedRevision: scope.revision, expectedGeneration: scope.nativeGeneration,
            });
            this.requireGeneration(scope.workspaceGeneration);
            validateClipKeys(result.document.clip);
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            this.authoredClipCatalogVersionState.update(version => version + 1);
            return result.document;
        }, true, scope.workspaceGeneration);
    }

    openAuthoredClipPreview(request: AuthoredClipPreviewRequest, generation: number): Promise<VisualClipPreview> {
        return this.enqueue('editor_authored_clip_preview_open', async () => {
            this.requireGeneration(generation);
            return readAuthoredClipPreview(await this.native<unknown>('editor_authored_clip_preview_open', {...request}));
        }, false, generation);
    }

    sampleAuthoredClipPreview(token: string, tick: number, generation: number): Promise<VisualClipPreview> {
        return this.enqueue('editor_authored_clip_preview_sample', async () => {
            this.requireGeneration(generation);
            return readAuthoredClipPreview(await this.native<unknown>('editor_authored_clip_preview_sample', {token, tick}));
        }, false, generation);
    }

    closeAuthoredClipPreview(token: string): Promise<void> {
        return this.enqueue('editor_authored_clip_preview_close', () =>
            this.native<void>('editor_authored_clip_preview_close', {token}));
    }

    openClipTimelineDraft(assetId: string, generation: number, expectedRevision: number): Promise<ClipTimelineDraft> {
        return this.enqueue('editor_clip_timeline_draft_open', async () => {
            this.requireGeneration(generation);
            const draft = await this.native<ClipTimelineDraft>('editor_clip_timeline_draft_open', {assetId, expectedRevision});
            validateClipKeys(draft.clip);
            return draft;
        }, false, generation);
    }

    editClipTimelineDraft(
        draftId: string, expectedDraftRevision: number, operation: ClipDraftOperation, generation: number,
    ): Promise<ClipTimelineDraft> {
        return this.enqueue('editor_clip_timeline_draft_edit', async () => {
            this.requireGeneration(generation);
            const draft = await this.native<ClipTimelineDraft>('editor_clip_timeline_draft_edit', {
                draftId, expectedDraftRevision, operation,
            });
            validateClipKeys(draft.clip);
            return draft;
        }, false, generation);
    }

    saveClipTimelineDraft(
        draftId: string, expectedDraftRevision: number, generation: number, expectedRevision: number,
    ): Promise<ClipTimelineDraft> {
        return this.enqueue('editor_clip_timeline_draft_save', async () => {
            this.requireGeneration(generation);
            const result = await this.native<SavedClipTimeline>('editor_clip_timeline_draft_save', {
                draftId, expectedDraftRevision, expectedRevision,
            });
            this.requireGeneration(generation);
            validateClipKeys(result.draft.clip);
            this.accept(result.snapshot);
            this.invalidateAssetCatalog();
            this.authoredClipCatalogVersionState.update(version => version + 1);
            return result.draft;
        }, true, generation);
    }

    closeClipTimelineDraft(draftId: string, discard: boolean): Promise<void> {
        return this.enqueue('editor_clip_timeline_draft_close', () =>
            this.native<void>('editor_clip_timeline_draft_close', {draftId, discard}));
    }

    openClipTimelinePreview(request: ClipTimelinePreviewRequest, generation: number): Promise<VisualClipPreview> {
        return this.enqueue('editor_clip_timeline_preview_open', async () => {
            this.requireGeneration(generation);
            return readAuthoredClipPreview(await this.native<unknown>('editor_clip_timeline_preview_open', {...request}));
        }, false, generation);
    }

    sampleClipTimelinePreview(
        token: string, tick: number, drag: TimelineKeyMove | null, generation: number,
    ): Promise<VisualClipPreview> {
        return this.enqueue('editor_clip_timeline_preview_sample', async () => {
            this.requireGeneration(generation);
            return readAuthoredClipPreview(await this.native<unknown>('editor_clip_timeline_preview_sample', {token, tick, drag}));
        }, false, generation);
    }

    openAnimationWorkspacePreview(
        target: AnimationWorkspaceTarget,
        clipIndex: number,
        expectedGeneration: number,
        expectedRevision: number,
        nativeGeneration: number,
        requestId: number,
    ): Promise<ScopedAnimationPreview> {
        return this.enqueue('editor_animation_workspace_open', async () => {
            this.requireGeneration(expectedGeneration);
            return readScopedAnimationPreview(await this.native<unknown>('editor_animation_workspace_open', {
                target, clipIndex, expectedRevision, expectedGeneration: nativeGeneration, requestId,
            }));
        }, false, expectedGeneration);
    }

    sampleAnimationWorkspacePreview(token: string, timeSeconds: number, expectedGeneration: number): Promise<ScopedAnimationPreview> {
        return this.enqueue('editor_animation_preview_sample', async () => {
            this.requireGeneration(expectedGeneration);
            return readScopedAnimationPreview(await this.native<unknown>('editor_animation_preview_sample', {token, timeSeconds}));
        }, false, expectedGeneration);
    }

    importedAnimationKeys(token: string, track: number, offset: number, generation: number): Promise<ImportedKeyPage> {
        return this.enqueue('editor_animation_preview_keys', () => {
            this.requireGeneration(generation);
            return this.native<ImportedKeyPage>('editor_animation_preview_keys', {token, track, offset});
        }, false, generation);
    }

    frameAnimationWorkspacePreview(token: string): Promise<void> {
        return this.native<void>('editor_prop_preview_frame', {token});
    }

    openAnimationPreview(
        entityKey: string,
        clipIndex: number,
        expectedGeneration: number,
        expectedRevision: number,
    ): Promise<AnimationPreview> {
        return this.enqueue(
            'editor_animation_preview_open',
            async () => {
                this.requireGeneration(expectedGeneration);
                return readAnimationPreview(
                    await this.native<unknown>('editor_animation_preview_open', {
                        entityKey,
                        clipIndex,
                        expectedRevision,
                    }),
                );
            },
            false,
            expectedGeneration,
        );
    }

    sampleAnimationPreview(
        token: string,
        timeSeconds: number,
        expectedGeneration: number,
    ): Promise<AnimationPreview> {
        return this.enqueue(
            'editor_animation_preview_sample',
            async () => {
                this.requireGeneration(expectedGeneration);
                return readAnimationPreview(
                    await this.native<unknown>('editor_animation_preview_sample', { token, timeSeconds }),
                );
            },
            false,
            expectedGeneration,
        );
    }

    closeAnimationPreview(token: string): Promise<void> {
        return this.enqueue(
            'editor_animation_preview_close',
            () => this.native<void>('editor_animation_preview_close', { token }),
            false,
        );
    }

    reserveViewport(): () => void {
        return this.viewportAttachment.reserve();
    }

    attachViewport(bounds: ViewportBounds): Promise<ViewportStatus> {
        return this.viewportAttachment.attach(bounds);
    }

    updateViewportBounds(bounds: ViewportBounds): Promise<ViewportStatus> {
        return this.viewportAttachment.updateBounds(bounds);
    }

    detachViewport(): Promise<ViewportStatus> {
        return this.viewportAttachment.detach();
    }

    refreshViewportStatus(): Promise<ViewportStatus> {
        return this.viewportAttachment.refreshStatus();
    }

    listenViewportInput(handler: (input: ViewportInput) => void): Promise<UnlistenFn> {
        return this.viewportAttachment.listenInput(handler);
    }

    clearError(): void {
        this.errorState.set(null);
    }

    private snapshotOperation(
        operation: string,
        args: Record<string, unknown> = {},
        replacesWorkspace = false,
        expected: {expectedGeneration?: number; expectedRevision?: number} = {},
    ): Promise<EditorSnapshot> {
        return this.enqueue(
            operation,
            async () => {
                this.requireGeneration(expected.expectedGeneration);
                const snapshot = await this.native<EditorSnapshot>(operation, {
                    ...args,
                    expectedRevision: expected.expectedRevision ?? this.revision(),
                });
                return this.accept(snapshot, replacesWorkspace);
            },
            true,
            expected.expectedGeneration,
        );
    }

    private revision(): number {
        const snapshot = this.snapshotState();
        if (!snapshot)
            throw new EditorClientError('not_open', 'editor_execute', 'Open a scene before editing it.');
        return snapshot.revision;
    }

    private requireGeneration(expected?: number): void {
        if (expected !== undefined && expected !== this.workspaceGeneration()) {
            throw new Error('The workspace changed. Select the asset again.');
        }
    }

    private invalidateAssetCatalog(): void {
        // Retain the displayed catalog until a fresh result can replace it atomically.
        // Dropping an older request also prevents it from repopulating this cache.
        this.assetCatalogStale = true;
        this.assetRequest = null;
        this.assetCatalogVersionState.update(version => version + 1);
    }

    private accept(snapshot: unknown, replacesWorkspace = false): EditorSnapshot {
        if (!validEditorSnapshot(snapshot)) {
            throw new Error('The native editor returned an incompatible project or scene snapshot.');
        }
        if (replacesWorkspace) {
            this.assetsState.set(null);
            this.workspaceGenerationState.update(generation => generation + 1);
        }
        return this.publishSnapshot(snapshot);
    }

    private publishSnapshot(snapshot: EditorSnapshot): EditorSnapshot {
        this.snapshotState.set(snapshot);
        this.watchChanges();
        this.collisionsState.set(null);
        return snapshot;
    }

    private enqueue<T>(
        operation: string,
        action: () => Promise<T>,
        recoverSnapshot = false,
        expectedGeneration?: number,
    ): Promise<T> {
        if (expectedGeneration !== undefined && expectedGeneration !== this.workspaceGeneration()) {
            return Promise.reject(this.clientError(operation, new Error('The workspace changed. Select the setting or asset again.')));
        }
        if (this.pendingState() >= 256) {
            return Promise.reject(
                this.recordError(
                    operation,
                    new EditorClientError(
                        'busy',
                        operation,
                        'Editor command queue is full; coalesce continuous input.',
                    ),
                ),
            );
        }
        this.pendingState.update((pending) => pending + 1);
        const result = this.queue.then(async () => {
            try {
                this.assertNative(operation);
                const value = await action();
                this.errorState.set(null);
                return value;
            } catch (cause: unknown) {
                if (expectedGeneration !== undefined && expectedGeneration !== this.workspaceGeneration()) {
                    throw this.clientError(operation, cause);
                }
                // Refresh the in-memory authoritative state, never reload the disk file.
                // Rejected edits are not retried automatically against a new revision.
                if (recoverSnapshot && this.snapshotState() && !this.destroyed) {
                    try {
                        this.accept(await this.native<EditorSnapshot>('editor_snapshot'));
                    } catch {
                        /* Retain the last known document if recovery is unavailable. */
                    }
                }
                throw this.recordError(operation, cause);
            }
        });
        this.queue = result.then(
            () => undefined,
            () => undefined,
        );
        return result.finally(() => this.pendingState.update((pending) => pending - 1));
    }

    private native<T>(operation: string, args?: Record<string, unknown>): Promise<T> {
        try {
            this.assertNative(operation);
        } catch (cause: unknown) {
            return Promise.reject(cause);
        }
        return this.transport.invoke<T>(operation, args);
    }

    private assertNative(operation: string): void {
        if (!this.nativeAvailable || this.destroyed) {
            throw new EditorClientError(
                'unavailable',
                operation,
                this.destroyed
                    ? 'The editor service has been destroyed.'
                    : 'Native editor features require the Tauri desktop app.',
            );
        }
    }

    private recordError(operation: string, cause: unknown): EditorClientError {
        const error = this.clientError(operation, cause);
        this.errorState.set(error);
        return error;
    }

    private clientError(operation: string, cause: unknown): EditorClientError {
        const backend =
            typeof cause === 'object' &&
            cause !== null &&
            'code' in cause &&
            typeof cause.code === 'string' &&
            'message' in cause &&
            typeof cause.message === 'string'
                ? {code: cause.code, message: cause.message}
                : null;
        const message = backend
            ? backend.message
            : cause instanceof Error
                ? cause.message
                : typeof cause === 'string'
                    ? cause
                    : 'The native editor operation failed.';
        return (
            cause instanceof EditorClientError
                ? cause
                : new EditorClientError(
                    backend
                        ? backend.code === 'conflict'
                            ? 'conflict'
                            : 'backend'
                        : operation !== 'editor_execute_incremental' && /revision conflict/i.test(message)
                            ? 'conflict'
                            : 'backend',
                    operation,
                    message,
                    cause,
                )
        );
    }
}
