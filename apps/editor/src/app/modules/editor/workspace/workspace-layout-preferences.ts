import {drawerSettings} from '../../../shared/components/drawer/drawer-settings';
import {DrawerLayout, type PanelSizes} from '../../../shared/components/drawer/drawer-layout';
import {computed, effect, inject, Injectable, signal, type Signal} from '@angular/core';
import {isConfigObject} from '../../../shared/models/config.model';
import {EditorComponentService} from '../../../shared/services/editor-component.service';
import {EditorService} from '../../../core/editor/editor.service';
import {ViewportEditorService} from '../../../core/editor/viewport-editor.service';
import {
    readWorkspaceLayoutScope, WORKSPACE_LAYOUT_GENERATION, WORKSPACE_LAYOUT_SCOPE, type WorkspaceLayoutScope,
} from '../../../shared/services/layout-preferences-storage';

function workspaceLayoutScope(): Signal<WorkspaceLayoutScope> {
    const editor = inject(EditorService);
    const viewport = inject(ViewportEditorService);
    const hasWorkspace = computed(() => editor.snapshot() != null);
    const nativeGeneration = computed(() => viewport.state()?.workspace_generation ?? null);
    const resolved = signal<{local: number; native: number; scope: string | false} | null>(null);

    effect(onCleanup => {
        const local = editor.workspaceGeneration();
        const native = nativeGeneration();
        if (!editor.nativeAvailable || !hasWorkspace() || native === null) return;
        let active = true;
        onCleanup(() => { active = false; });
        void readWorkspaceLayoutScope(native).then(
            scope => { if (active) resolved.set({local, native, scope}); },
            () => { if (active) resolved.set({local, native, scope: false}); },
        );
    });

    return computed(() => {
        if (!editor.nativeAvailable || !hasWorkspace()) return null;
        const native = nativeGeneration();
        if (native === null) return false;
        const result = resolved();
        return result?.local === editor.workspaceGeneration() && result.native === native
            ? result.scope
            : undefined;
    });
}

export const WORKSPACE_LAYOUT_SCOPE_PROVIDER = [
    {provide: WORKSPACE_LAYOUT_SCOPE, useFactory: workspaceLayoutScope},
    {provide: WORKSPACE_LAYOUT_GENERATION, useFactory: () => inject(EditorService).workspaceGeneration},
];

export const WORKSPACE_LAYOUTS = [
    {id: 'build', label: 'Build'},
    {id: 'level', label: 'Level design'},
    {id: 'lighting', label: 'Lighting'},
    {id: 'animation', label: 'Animation'},
    {id: 'playtest', label: 'Playtest'},
    {id: 'focus', label: 'Focus'},
] as const;

export type WorkspaceLayoutPreset = typeof WORKSPACE_LAYOUTS[number]['id'];
export type DockEdge = 'top' | 'bottom' | 'left' | 'right';
export type WorkspaceDock = 'hierarchy' | 'details' | 'assets';

type DockState = Partial<Record<WorkspaceDock, boolean>>;
interface LayoutState {
    preset: WorkspaceLayoutPreset;
    docks?: DockState;
    reversed?: boolean;
    assetEdge?: DockEdge;
    grouped?: boolean;
    assetsPinned?: boolean;
    fourViews?: boolean;
    sizes?: PanelSizes;
    preferred?: 'hierarchy' | 'details';
}
interface SavedLayout extends LayoutState { name: string }
type LayoutConfig = Partial<LayoutState> & {saved?: SavedLayout[]};

function decodeState(value: unknown): LayoutState {
    const state: LayoutState = {preset: 'build'};
    if (!isConfigObject(value)) return state;
    state.preset = WORKSPACE_LAYOUTS.find(layout => layout.id === value['preset'])?.id ?? 'build';
    const edge = value['assetEdge'];
    if (edge === 'top' || edge === 'bottom' || edge === 'left' || edge === 'right') state.assetEdge = edge;
    if (value['assetsPinned'] === true) state.assetsPinned = true;
    if (value['fourViews'] === true) state.fourViews = true;
    if (value['grouped'] === true) state.grouped = true;
    if (isConfigObject(value['sizes'])) {
        state.sizes = Object.fromEntries(Object.entries(value['sizes']).map(([key, size]) => {
            const {width, height, collapsed} = drawerSettings(size);
            return [key, {width, height, collapsed}];
        }));
    }
    if (value['reversed'] === true) state.reversed = true;
    if (value['preferred'] === 'details' || value['preferred'] === 'hierarchy') state.preferred = value['preferred'];
    const docks = value['docks'];
    if (isConfigObject(docks)) {
        state.docks = {};
        for (const key of ['hierarchy', 'details', 'assets'] as const) {
            if (typeof docks[key] === 'boolean') state.docks[key] = docks[key];
        }
    }
    return state;
}

function decodeLayout(value: unknown): LayoutConfig {
    const config: LayoutConfig = decodeState(value);
    if (!isConfigObject(value) || !Array.isArray(value['saved'])) return config;
    const saved = new Map<string, SavedLayout>();
    for (const item of value['saved']) {
        if (!isConfigObject(item) || typeof item['name'] !== 'string') continue;
        const name = item['name'].trim().slice(0, 40);
        if (name) saved.set(name, {...decodeState(item), name});
    }
    return {...config, saved: [...saved.values()]};
}

@Injectable()
export class WorkspaceLayoutPreferences {
    private readonly component = inject(EditorComponentService);
    private readonly config = signal<LayoutConfig>({preset: 'build'});
    readonly preset = computed<WorkspaceLayoutPreset>(() => this.config().preset ?? 'build');
    readonly compact = signal(false);

    private readonly drawers = inject(DrawerLayout, {optional: true});
    readonly assetEdge = computed(() => this.config().assetEdge ?? 'bottom');
    readonly fourViews = computed(() => !!this.config().fourViews);
    readonly assetsPinned = computed(() => !!this.config().assetsPinned);
    readonly grouped = computed(() => this.config().grouped === true);
    readonly reversed = computed(() => this.config().reversed === true);
    readonly saved = computed(() => this.config().saved ?? []);
    private readonly preferredSide = computed(() => this.config().preferred ??
        (this.preset() === 'playtest' ? 'details' : 'hierarchy'));
    private readonly docks = computed<Record<WorkspaceDock, boolean>>(() => {
        const docks = {
            hierarchy: ['build','level'].includes(this.preset()),
            details: !['focus','animation'].includes(this.preset()),
            assets: false,
            ...this.config().docks,
        };
        if ((this.compact() || this.grouped()) && docks.hierarchy && docks.details) {
            const otherSide = this.preferredSide() === 'hierarchy' ? 'details' : 'hierarchy';
            return {...docks, [otherSide]: false};
        }
        return docks;
    });
    readonly hierarchy = computed(() => this.docks().hierarchy);
    readonly details = computed(() => this.docks().details);
    readonly assets = computed(() => this.docks().assets);

    constructor() {
        this.component.connectConfig<LayoutConfig>(() => 'editor.workspace-view', this.config, {preset: 'build'}, decodeLayout);
    }

    select(preset: WorkspaceLayoutPreset): void {
        const defaults: LayoutState = preset === 'level'
            ? {preset, docks: {assets: true}, assetsPinned: true, assetEdge: 'bottom'}
            : preset === 'lighting' ? {preset, preferred: 'details'} : {preset};
        this.config.update(({saved}) => saved ? {...defaults, saved} : defaults);
    }

    reset(): void {
        this.select('build');
        this.drawers?.reset();
    }

    setFourViews(fourViews: boolean): void {
        this.config.update(state => ({...state, fourViews}));
    }

    pinAssets(pinned: boolean): void {
        this.config.update(state => ({...state, assetsPinned: pinned}));
    }

    dismissAssets(): void {
        if (this.assets() && !this.assetsPinned()) this.setDock('assets', false);
    }

    groupSides(grouped: boolean): void {
        this.config.update(state => ({...state, grouped}));
    }

    dock(panel: WorkspaceDock, edge: DockEdge): void {
        if (panel === 'assets') {
            this.config.update(state => ({...state, assetEdge: edge, assetsPinned: true}));
        } else if (edge === 'left' || edge === 'right') {
            const reversed = panel === 'hierarchy' ? edge === 'right' : edge === 'left';
            this.config.update(state => ({...state, reversed, grouped: false}));
        }
        this.show(panel);
    }

    swapSides(): void {
        this.config.update(state => ({...state, reversed: !state.reversed}));
    }

    save(label: string): void {
        const name = label.trim().slice(0, 40);
        if (!name) return;
        const entry = {...decodeState(this.config()), sizes: this.drawers?.capture(), name};
        this.config.update(state => ({...state, saved: [...this.saved().filter(item => item.name !== name), entry]}));
    }

    restore(item: SavedLayout): void {
        this.config.set({...decodeState(item), saved: this.saved()});
        if (item.sizes) this.drawers?.restore(item.sizes);
    }

    remove(name: string): void {
        this.config.update(state => ({...state, saved: this.saved().filter(item => item.name !== name)}));
    }

    show(dock: WorkspaceDock): void {
        this.setDock(dock, true);
    }

    toggle(dock: WorkspaceDock): void {
        this.setDock(dock, !this.docks()[dock]);
    }

    private setDock(dock: WorkspaceDock, visible: boolean): void {
        this.config.update(state => ({
            ...state,
            ...(visible && dock !== 'assets' ? {preferred: dock} : {}),
            docks: {...state.docks, [dock]: visible},
        }));
    }
}
