import {
    afterNextRender,
    Component,
    computed,
    inject,
    Injector,
    input,
    linkedSignal,
    output,
    signal,
    viewChild
} from '@angular/core';
import type {SceneId, SceneState, Vec2, Vec3} from '../../../../core/editor/editor.models';
import type {WorldStarter} from '../world-builder/world-builder.models';
import type {WorldRegion} from '../../../../core/editor/scene-flow.models';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import type {WorldRegionRetryRequest, WorldStreamingStatus} from '../../../../core/editor/viewport-editor.models';
import type {FoliagePreview, FoliageReview, ProjectObjectHit} from '../../../../core/editor/world-authoring.models';
import {FoliageTools} from '../foliage/foliage-tools';
import {projectWorldMap, projectWorldPoint} from './world-map-projection';
import {WorldGrid} from './world-grid';
import {WorldObjectSearch} from './world-object-search';
import {WorldStreamingMonitor} from './world-streaming-monitor';
import {WorldCanopyTools} from './world-canopy';
import {WorldTrailTools} from './world-trail';
import {WorldResidencyBudget} from './world-residency-budget';
import {WorldBuilder} from '../world-builder/world-builder';
import type {BuilderDraft, Point} from '../game-builder/game-builder.models';

export interface WorldPlayPoint {
    readonly worldId: SceneId;
    readonly position: Vec3;
}

interface MapPoint {
    readonly sceneId: SceneId;
    readonly position: Vec3;
}

interface MapPan {
    readonly pointer: number;
    readonly x: number;
    readonly y: number;
    readonly offset: Vec2;
}

const MAP_ZOOM_MAX = 16;

@Component({
    selector: 'editor-world-map',
    imports: [EditorIcon, FoliageTools, WorldGrid, WorldObjectSearch, WorldStreamingMonitor, WorldTrailTools, WorldCanopyTools,
        WorldResidencyBudget, WorldBuilder],
    templateUrl: './world-map.html',
    styleUrls: ['./world-map.scss', './world-map-canvas.scss'],
})
export class WorldMap {
    readonly regions = input<readonly WorldRegion[]>([]);
    readonly scenes = input<readonly SceneState[]>([]);
    readonly activeSceneId = input<SceneId | null>(null);
    readonly playing = input(false);
    readonly liveWorldId = input<SceneId | null>(null);
    readonly focusPosition = input<Vec3 | null>(null);
    readonly residentRegions = input<readonly SceneId[]>([]);
    readonly streaming = input<WorldStreamingStatus | null>(null);
    readonly streamAssetBytes = input<number | null>(null);
    readonly streamGpuTime = input<number | null>(null);
    readonly retryingRegion = input(false);
    readonly regionRetryError = input<string | null>(null);
    readonly retryRegionRequested = output<WorldRegionRetryRequest>();
    readonly foliageAgentReviewRequested = output<FoliageReview>();
    readonly openWorldRequested = output<SceneId>();
    readonly openAvailable = input(false);
    readonly authoringAvailable = input(false);
    readonly residencyAuthoring = input(false);
    readonly revealError = input<string | null>(null);
    readonly cellOpenError = input<string | null>(null);
    readonly terrainAvailable = input(false);
    readonly terrainRequested = output<SceneId>();
    readonly objectRequested = output<{ readonly hit: ProjectObjectHit; readonly ask: boolean }>();
    readonly playFromHereAvailable = input(false);
    readonly playError = input<string | null>(null);
    readonly selectionChanged = output<void>();
    readonly openCellRequested = output<SceneId>();
    readonly playFromHereRequested = output<WorldPlayPoint>();
    readonly configureRequested = output<void>();
    readonly builderPlayRequested = output<void>();
    readonly gameSetupRequested = output<Point | null>();
    protected readonly builder = linkedSignal(() => {
        this.playing();
        this.activeSceneId();
        return null as {sketch: BuilderDraft | null; proposal: boolean; starter?: WorldStarter} | null;
    });
    private readonly builderView = viewChild(WorldBuilder);
    readonly showingPreview = computed(() => this.builderView()?.viewing() ?? false);
    readonly building = computed(() => !!this.builder());
    protected readonly terrainOwner = computed(() => this.regions().find(r => r.scene === this.activeSceneId())?.world);
    protected readonly creatingGrid = signal(false);
    protected readonly searchOpen = signal(false);
    protected readonly canopyOpen = signal(false);
    protected readonly trailOpen = signal(false);
    protected readonly worlds = computed(() => [...new Set(this.regions().map(region => region.world))].sort());
    protected readonly foliagePreview = signal<FoliagePreview | null>(null);
    protected readonly playerMarker = computed(() => this.playing() ? this.markerPosition(this.focusPosition()) : null);
    protected readonly panning = signal(false);
    protected readonly scale = computed(() => {
        const bounds = this.projection()?.bounds;
        if (!bounds) return null;
        const distance = (bounds.maxX - bounds.minX) / this.zoom() / 3;
        const power = 10 ** Math.floor(Math.log10(distance));
        const metres = ([5, 2, 1].find(value => value * power <= distance) ?? 1) * power;
        return {metres, width: metres * this.zoom() * 100 / (bounds.maxX - bounds.minX)};
    });
    private readonly search = viewChild(WorldObjectSearch);
    private readonly trail = viewChild(WorldTrailTools);
    protected readonly drawingTrail = computed(() => this.trail()?.placingPoints() ?? false);
    protected readonly clearanceMarkers = computed(() =>
        this.trail()?.clearance()?.cells.flatMap(cell => cell.removals.flatMap(item => {
            const point = this.markerPosition(item.position);
            return point ? [point] : [];
        })) ?? [],
    );
    protected readonly trailGeometry = computed(() => {
        const bounds = this.projection()?.bounds;
        const trail = this.trail()?.stroke();
        if (!bounds || !trail) return null;
        const points = trail.points.map(([x, , z]) => projectWorldPoint(bounds, x, z));
        const extentX = bounds.maxX - bounds.minX;
        const extentZ = bounds.maxZ - bounds.minZ;
        const lines = points.slice(1).flatMap(([toX, toZ], index) => {
            const [x, z] = points[index];
            if (![x, z, toX, toZ].every(Number.isFinite)) return [];
            const dx = (toX - x) * extentX / 100;
            const dz = (toZ - z) * extentZ / 100;
            return [{x, z, length: Math.hypot(dx, dz) * 100 / extentX, angle: Math.atan2(dz, dx) * 180 / Math.PI}];
        });
        return {points: points.filter(point => point.every(Number.isFinite)), lines, reviewed: trail.reviewed};
    });
    private readonly injector = inject(Injector);
    private readonly scenesById = computed(() => new Map(this.scenes().map(scene => [scene.id, scene])));
    private readonly worldOverride = linkedSignal({
        source: this.worlds,
        computation: (worlds, previous): SceneId | null =>
            previous?.value && worlds.includes(previous.value) ? previous.value : null,
    });
    protected readonly worldId = computed(() => {
        const worlds = this.worlds();
        const live = this.liveWorldId();
        const active = this.activeSceneId();
        return live && worlds.includes(live) ? live
            : this.worldOverride() ?? (active && worlds.includes(active) ? active : null)
            ?? this.regions().find(region => region.scene === active)?.world ?? worlds[0] ?? null;
    });
    protected readonly projection = computed(() => projectWorldMap(
        this.regions().filter(region => region.world === this.worldId()),
        ({bounds: {min, max}}) => ({minX: min[0], minZ: min[2], maxX: max[0], maxZ: max[2]}),
    ));
    protected readonly zoom = linkedSignal({source: this.worldId, computation: () => 1});
    protected readonly offset = linkedSignal({source: this.worldId, computation: (): Vec2 => [0, 0]});
    private readonly currentRegions = computed(() => this.projection()?.cells.map(({cell}) => cell) ?? []);
    private readonly resident = computed(() => new Set(this.residentRegions()));
    private readonly latestRegionEvent = computed(() => new Map(
        this.streaming()?.events.map(event => [event.scene_id, event.phase]) ?? [],
    ));
    private readonly chosen = linkedSignal({
        source: () => ({regions: this.currentRegions(), active: this.activeSceneId()}),
        computation: ({regions, active}, previous): SceneId | null => {
            const selected = previous?.source.active !== active ? active : previous?.value;
            return selected && regions.some(region => region.scene === selected) ? selected : null;
        },
    });
    protected readonly selection = computed(() => this.currentRegions().find(region => region.scene === this.chosen()));
    protected readonly foliageMarkers = computed(() => {
        const preview = this.foliagePreview();
        if (!preview || this.playing() || this.trailOpen() || preview.scene_id !== this.activeSceneId() ||
            preview.scene_id !== this.selection()?.scene) return [];
        return [
            ...preview.placements.map(item => ({position: item.position, erase: false})),
            ...preview.removals.map(item => ({position: item.position, erase: true})),
        ].flatMap(({position, erase}) => {
            const point = this.markerPosition(position);
            return point ? [{point, erase}] : [];
        });
    });
    private readonly point = linkedSignal({
        source: () => this.selection()?.scene,
        computation: (): MapPoint | null => null,
    });
    protected readonly startPoint = computed(() => {
        const selected = this.selection();
        return selected ? this.point() ?? {sceneId: selected.scene, position: this.cellCenter(selected)} : null;
    });
    protected readonly marker = computed(() => this.markerPosition(this.startPoint()?.position));
    private pan: MapPan | null = null;

    showBuilder(sketch: BuilderDraft | null = null, proposal = false, starter?: WorldStarter): void {
        if (this.playing()) return;
        const owner = this.terrainOwner();
        if (owner) {
            this.openWorldRequested.emit(owner);
            return;
        }
        this.creatingGrid.set(false);
        this.trailOpen.set(false);
        this.searchOpen.set(false);
        this.foliagePreview.set(null);
        this.builder.set({sketch, proposal, starter});
    }

    showSearch(): void {
        if (!this.authoringAvailable() || this.playing()) return;
        this.builder.set(null);
        this.creatingGrid.set(false);
        this.searchOpen.set(true);
        afterNextRender(() => this.search()?.focus(), {injector: this.injector});
    }

    protected toggleTrails(): void {
        this.foliagePreview.set(null);
        this.trailOpen.update(open => !open);
    }

    protected openGrid(): void {
        this.trailOpen.set(false);
        this.searchOpen.set(false);
        this.foliagePreview.set(null);
        this.creatingGrid.set(true);
    }

    protected label(id: SceneId): string {
        const file = this.scenesById().get(id)?.asset_path.split('/').pop()?.replace(/\.json$/i, '');
        return file && file !== id ? file : id;
    }

    protected status(id: SceneId): string {
        if (this.playing()) {
            if (this.resident().has(id)) return 'Loaded';
            switch (this.latestRegionEvent().get(id)) {
                case 'queued':
                    return 'Queued';
                case 'loading':
                    return 'Loading';
                case 'failed':
                    return 'Failed';
                default:
                    return 'Unloaded';
            }
        }
        if (id === this.activeSceneId()) return 'Editing';
        return this.scenesById().get(id)?.dirty ? 'Unsaved' : 'Available';
    }

    protected chooseWorld(id: SceneId): void {
        if (!this.playing() && this.worlds().includes(id)) this.worldOverride.set(id);
    }

    protected chooseCell(region: WorldRegion): void {
        this.selectRegion(region);
        this.point.set(null);
    }

    protected chooseMapPoint(event: MouseEvent, region: WorldRegion): void {
        this.selectRegion(region);
        if (event.detail === 0) {
            this.point.set(null);
            return;
        }
        const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
        if (bounds.width <= 0 || bounds.height <= 0) return;
        const relative = (value: number, origin: number, span: number) => Math.max(0, Math.min(1, (value - origin) / span));
        const [min, max] = [region.bounds.min, region.bounds.max];
        const position: Vec3 = [
            min[0] + relative(event.clientX, bounds.left, bounds.width) * (max[0] - min[0]),
            this.cellCenter(region)[1],
            min[2] + relative(event.clientY, bounds.top, bounds.height) * (max[2] - min[2]),
        ];
        this.point.set({sceneId: region.scene, position});
        if (event.detail === 1) this.trail()?.addFromMap(position);
    }

    protected openMapCell(id: SceneId): void {
        if (!this.drawingTrail()) this.openCell(id);
    }

    protected openCell(id = this.selection()?.scene): void {
        if (id && this.openAvailable() && !this.playing()) this.openCellRequested.emit(id);
    }

    protected playFromHere(): void {
        const start = this.startPoint();
        const world = this.worldId();
        if (this.playFromHereAvailable() && !this.playing() && start && world) {
            this.playFromHereRequested.emit({worldId: world, position: start.position});
        }
    }

    protected fit(): void {
        this.zoom.set(1);
        this.offset.set([0, 0]);
    }

    protected wheel(event: WheelEvent): void {
        if (event.ctrlKey || event.metaKey) return;
        event.preventDefault();
        const bounds = (event.currentTarget as HTMLElement).getBoundingClientRect();
        this.zoomAt(event.deltaY < 0 ? 1.2 : 1 / 1.2, [
            event.clientX - bounds.left - bounds.width / 2,
            event.clientY - bounds.top - bounds.height / 2,
        ]);
    }

    protected zoomAt(factor: number, anchor: Vec2 = [0, 0]): void {
        const current = this.zoom();
        const next = Math.max(1, Math.min(MAP_ZOOM_MAX, current * factor));
        if (next === current) return;
        if (next === 1) {
            this.fit();
            return;
        }
        const ratio = next / current;
        const [x, y] = this.offset();
        this.offset.set([anchor[0] + (x - anchor[0]) * ratio, anchor[1] + (y - anchor[1]) * ratio]);
        this.zoom.set(next);
    }

    protected panStart(event: PointerEvent): void {
        const target = event.target as HTMLElement;
        if (event.button !== 1 && (event.button !== 0 || target.closest('button'))) return;
        this.pan = {pointer: event.pointerId, x: event.clientX, y: event.clientY, offset: this.offset()};
        (event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId);
    }

    protected panMove(event: PointerEvent): void {
        const pan = this.pan;
        if (!pan || event.pointerId !== pan.pointer) return;
        const x = event.clientX - pan.x;
        const y = event.clientY - pan.y;
        if (!this.panning() && Math.hypot(x, y) < 3) return;
        this.panning.set(true);
        this.offset.set([pan.offset[0] + x, pan.offset[1] + y]);
    }

    protected panEnd(event: PointerEvent): void {
        if (event.pointerId !== this.pan?.pointer) return;
        this.pan = null;
        this.panning.set(false);
    }

    private selectRegion(region: WorldRegion): void {
        if (this.chosen() !== region.scene) this.selectionChanged.emit();
        this.chosen.set(region.scene);
    }

    private cellCenter({bounds: {min, max}}: WorldRegion): Vec3 {
        return [(min[0] + max[0]) / 2, min[1] <= 0 && max[1] >= 0 ? 0 : (min[1] + max[1]) / 2,
            (min[2] + max[2]) / 2];
    }

    private markerPosition(position: Vec3 | null | undefined): Vec2 | null {
        const bounds = this.projection()?.bounds;
        if (!position || !bounds) return null;
        const point = projectWorldPoint(bounds, position[0], position[2]);
        return point.every(value => Number.isFinite(value) && value >= 0 && value <= 100) ? point : null;
    }
}
