import {ActionError} from '../../components/action-error/action-error';
import {
    afterNextRender,
    afterRenderEffect,
    Component,
    computed,
    effect,
    ElementRef,
    inject,
    Injector,
    input,
    output,
    signal,
    untracked,
    viewChild
} from '@angular/core';
import type {EntityKey, FolderId} from '../../../../core/editor/editor.models';
import {
    allowsFolder,
    OBJECT_MENU_GROUPS,
    type ObjectMenuAction,
    type ObjectMenuEntry
} from '../../../../core/editor/editor-object-menu';
import {EditorPane} from '../../../../shared/components/pane/pane';
import {Drawer} from '../../../../shared/components/drawer/drawer';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import type {DialogSettings} from '../../../../shared/components/dialog/dialog-settings';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import type {Config} from '../../../../shared/models/config.model';
import type {DrawerSettings} from '../../../../shared/components/drawer/drawer-settings';
import {hierarchyQuery} from './hierarchy-query';
import {hierarchyIcon, hierarchyTypes, type SceneEntitiesModel} from './scene-entities.model';
import {HierarchyMeshVisibility} from './hierarchy-mesh-visibility';
import {EditorComponentService} from '../../../../shared/services/editor-component.service';
import {folderColors, HierarchyPreferences, type HierarchyFilter} from './hierarchy-preferences';
import {HierarchySavedFilters} from './hierarchy-saved-filters';
import {SceneIsolation} from './scene-isolation-status';
import {SelectionHistory} from './selection-history';
import {CommandBuilder} from '../../../../core/editor/editor.models';
import {EditorThemeService} from '../../../../core/editor/settings/editor-theme.service';
import {SceneEditingService} from '../scene-editing.service';
import {
    buildHierarchy,
    canReparentEntity,
    entityHierarchyKey,
    expandHierarchyBranch,
    folderHierarchyKey,
    hierarchyAncestors,
    type HierarchyItem,
    type HierarchyKey,
    type HierarchyRow,
    hierarchySubtreeKeys,
    visibleHierarchyRows
} from './hierarchy-tree';
import {hierarchyScrollTop, renderHierarchyWindow} from './hierarchy-viewport';
import {PropAssetSelection} from '../prefabs/prop-asset-selection';
import {PropWorkspaceService} from '../prop-workspace/prop-workspace.service';
import {EditorService} from '../../../../core/editor/editor.service';
import {ContextActionBuilder} from '../../../../shared/actions/context-action';
import {ContextMenuBuilder, type ContextMenuItem} from '../../../../shared/builder/context-menu-builder';
import {EditorContextMenuTrigger} from '../../../../shared/components/context-menu/context-menu-trigger';
import {ContextMenuService} from '../../../../shared/components/context-menu/context-menu.service';
import {
    type FolderDestination,
    type FolderEdit,
    type HierarchyFolderCommand,
    HierarchyFolderEditor,
} from './hierarchy-folder-editor';

export interface HierarchyReparentRequest {
    readonly key: EntityKey;
    readonly parent: EntityKey | null;
    readonly keys?: readonly EntityKey[];
    readonly keepWorld?: boolean;
}

export interface HierarchyCreateRequest {
    readonly action: ObjectMenuAction;
    readonly folder: FolderId | null;
}

interface CreationMenuContext {readonly contextKey: string; readonly folder: FolderId | null}

interface EntityMenuContext extends CreationMenuContext {
    readonly key: EntityKey;
}

interface FolderMenuContext extends CreationMenuContext {
    readonly id: FolderId;
}

interface HierarchyParenting {
    readonly child: EntityKey;
    readonly keys: readonly EntityKey[];
    readonly context: string;
    readonly mode: 'picker' | 'tree';
}

type HierarchyDrop = {readonly key: HierarchyKey | null; readonly valid: boolean};

type HierarchyDragSession = {
    readonly context: string;
    readonly rowKey: HierarchyKey;
} & (
    | { readonly kind: 'entity'; readonly key: EntityKey; readonly roots: readonly EntityKey[] }
    | { readonly kind: 'folder'; readonly id: FolderId }
    );

const HIERARCHY_DRAG_TYPE = 'application/x-game-engine-hierarchy-item';
let nextHierarchyId = 0;

@Component({
    selector: 'scene-entities-panel',
    imports: [ActionError, EditorPane, Drawer, EditorIcon, EditorDialog, EditorSearchPicker, EditorContextMenuTrigger, HierarchyFolderEditor, HierarchySavedFilters],
    templateUrl: './scene-entities-panel.html',
    providers: [HierarchyMeshVisibility, EditorComponentService, HierarchyPreferences],
    styleUrls: ['./scene-entities-panel.scss', './hierarchy-actions.scss', './hierarchy-rows.scss'],
})
export class SceneEntitiesPanel {
    readonly scene = input.required<SceneEntitiesModel>();
    readonly drawerSide = input<'left' | 'right'>('left');
    readonly drawerMaxWidth = input('60%');
    readonly selectedKeys = input<readonly EntityKey[]>([]);
    readonly disabled = input(false);
    readonly foldersEnabled = input(false);
    readonly batchParentingEnabled = input(false);
    readonly creationActions = input<readonly ObjectMenuAction[]>([]);
    readonly sceneLabel = input('Scene');
    readonly contextKey = input('');
    readonly actionError = input<string | null>(null);
    readonly actionErrorDismissed = output<void>();
    readonly creationStatus = input<string | null>(null);
    readonly selectionRequested = output<EntityKey>();
    readonly frameRequested = output<EntityKey>();
    readonly selectingForFrame = input<EntityKey | null>(null);
    readonly selectionSetRequested = output<readonly EntityKey[]>();
    readonly usagesRequested = output<EntityKey>();
    readonly deleteRequested = output<EntityKey>();
    readonly askAgentRequested = output<EntityKey>();
    readonly reparentRequested = output<HierarchyReparentRequest>();
    readonly folderRequested = output<HierarchyFolderCommand>();
    readonly creationRequested = output<HierarchyCreateRequest>();

    private readonly theme = inject(EditorThemeService, {optional: true});
    private readonly editing = inject(SceneEditingService, {optional: true});
    protected readonly meshes = inject(HierarchyMeshVisibility);
    protected readonly preferences = inject(HierarchyPreferences);
    protected readonly isolation = inject(SceneIsolation, {optional: true});
    protected readonly isolated = computed(() => this.isolation?.active() && this.isolation.available()
        ? hierarchySubtreeKeys(this.forest(), this.isolation.roots()) : null);
    protected readonly history = new SelectionHistory();
    protected readonly filtersOpen = signal(false);
    protected readonly folderColors = folderColors;
    protected readonly hierarchyIcon = hierarchyIcon;
    protected readonly types = Object.entries(hierarchyTypes);
    protected readonly typeFilter = signal('');
    protected readonly filtering = computed(() => !!this.search().trim() || !!this.typeFilter());
    protected readonly rowHeight = computed(() => {
        const density = this.theme?.density?.();
        return density === 'compact' ? 24 : density === 'comfortable' ? 32 : 28;
    });
    protected readonly rename = signal<{key: EntityKey; name: string; generation: number; scene: string} | null>(null);
    private readonly nameInput = viewChild<ElementRef<HTMLInputElement>>('nameInput');
    protected readonly treeId = `editor-hierarchy-${nextHierarchyId++}`;
    protected readonly selection = computed(() => new Set(this.selectedKeys()));
    protected readonly collapsed = signal<ReadonlySet<HierarchyKey>>(new Set());
    protected readonly focusKey = signal<HierarchyKey | null>(null);
    private readonly parenting = signal<HierarchyParenting | null>(null);
    protected readonly parentingChild = computed(() => this.parenting()?.child ?? null);
    protected readonly parentPickerOpen = computed(() => this.parenting()?.mode === 'picker');
    protected readonly parentChoice = signal<EntityKey | null>(null);
    protected readonly parentingName = computed(() => {
        const session = this.parenting();
        if (!session) return '';
        return session.keys.length > 1
            ? `${session.keys.length} selected objects`
            : this.forest().byKey.get(session.child)?.name ?? '';
    });
    protected readonly parentPickerConfig: Config<DialogSettings> = {
        width: '29rem',
        resizable: false,
        expandable: false
    };
    protected readonly parentPickerHintId = this.treeId + '-parent-picker-help';
    protected readonly keepWorld = signal(true);
    protected readonly dropTarget = signal<HierarchyDrop | null>(null);
    protected readonly search = signal('');
    protected readonly folderEdit = signal<FolderEdit | null>(null);
    private readonly localError = signal<string | null>(null);
    protected readonly error = computed(() => this.localError() ?? this.actionError());

    protected readonly status = signal<string | null>(null);
    private readonly scrollTop = signal(0);
    private readonly viewportHeight = signal(280);
    private readonly drawer = viewChild(Drawer);
    private readonly tree = viewChild<ElementRef<HTMLElement>>('tree');
    private readonly searchBox = viewChild<ElementRef<HTMLInputElement>>('searchBox');
    private readonly newFolder = viewChild<ElementRef<HTMLButtonElement>>('newFolder');
    private readonly injector = inject(Injector);
    private previousContext: string | null = null;
    private previousSelectionIdentity = '';
    private previousRowParents: ReadonlyMap<HierarchyKey, HierarchyKey | null> = new Map();
    private selectionAnchor: EntityKey | null = null;
    private readonly dragSession = signal<HierarchyDragSession | null>(null);
    protected readonly dragActive = computed(() => this.dragSession() !== null);
    private typeahead = '';
    private typeaheadTime = 0;

    protected readonly renderedRows = computed(() => {
        const active = this.activeKey();
        const activeIndex = active ? this.rowIndices().get(active) : undefined;
        return renderHierarchyWindow(this.rows(), this.rowHeight(), this.scrollTop(), this.viewportHeight(), activeIndex);
    });
    private readonly forest = computed(() => {
        const scene = this.scene();
        return buildHierarchy(scene.entities, scene.organization);
    });
    private readonly rowIndices = computed(() => new Map(this.rows().map(row => [row.key, row.index])));
    protected readonly activeKey = computed(() => {
        const indices = this.rowIndices();
        const focused = this.focusKey();
        if (focused && indices.has(focused)) return focused;
        return this.selectedKeys().map(entityHierarchyKey).find(key => indices.has(key)) ?? this.rows()[0]?.key ?? null;
    });
    protected readonly activeId = computed(() => this.activeKey() ? this.rowId(this.activeKey()!) : null);
    protected readonly primary = computed(() => this.forest().byKey.get(this.selectedKeys()[0]) ?? null);
    protected readonly hiddenSelection = computed(() => {
        const selected = this.primary();
        return selected && this.filtering() && !this.rowIndices().has(entityHierarchyKey(selected.key)) ? selected : null;
    });
    protected readonly totalHeight = computed(() => this.rows().length * this.rowHeight());
    protected readonly knownEntities = computed(() => this.forest().byKey);
    private readonly query = computed(() => hierarchyQuery(this.search(), this.typeFilter(), {
        hidden: this.meshes.hidden(), locked: this.meshes.locked(),
    }));
    protected readonly rows = computed(() => {
        const {text, include} = this.query();
        return visibleHierarchyRows(this.forest(), this.collapsed(), text,
            include ? item => item.kind === 'entity' && include(item.entity) : undefined);
    });
    protected readonly directMatches = computed(() => {
        if (!this.filtering()) return [];
        const {text, include} = this.query();
        const query = text.toLocaleLowerCase();
        return this.scene().entities.filter(entity =>
            entity.name.toLocaleLowerCase().includes(query) && (!include || include(entity))).map(entity => entity.key);
    });
    protected readonly canCollapseAll = computed(() =>
        !this.disabled() && (this.filtering()
            ? this.forest().rowChildren.size > 1
            : this.rows().some(row => row.expanded)),
    );
    protected readonly canMoveSelection = computed(() =>
        this.canEditFolders() && this.canOrganize(this.selectedKeys()),
    );
    protected readonly canMoveToRoot = computed(() => {
        const key = this.parentingChild() ?? this.primary()?.key;
        return key !== undefined && this.canDropOnRoot(key);
    });
    protected readonly folderDestinations = computed(() => {
        const edit = this.folderEdit();
        if (edit?.kind !== 'move-folder' && edit?.kind !== 'move-objects') return [];
        const forest = this.forest();
        const destinations: FolderDestination[] = [];
        let canUse: (id: FolderId | null) => boolean;
        if (edit.kind === 'move-folder') {
            canUse = id => this.canMoveFolder(edit.id, id);
        } else {
            if (!this.canOrganize(edit.roots)) return [];
            const current = forest.membership.get(edit.roots[0]) ?? null;
            const uniform = edit.roots.every(key => (forest.membership.get(key) ?? null) === current);
            canUse = id => !uniform || id !== current;
        }
        if (canUse(null)) destinations.push({id: null, label: 'Scene root'});
        for (const folder of forest.folders.values()) {
            if (!canUse(folder.id)) continue;
            const path = hierarchyAncestors(forest, folderHierarchyKey(folder.id)).map(key => forest.items.get(key)?.name);
            destinations.push({id: folder.id, label: [...path.reverse(), folder.name].join(' / ')});
        }
        return destinations;
    });
    private readonly draggedEntityKey = computed(() => {
        const drag = this.dragSession();
        return drag?.kind === 'entity' ? drag.key : null;
    });
    private readonly forbiddenParents = computed(() => {
        const source = this.draggedEntityKey() ?? this.parentingChild();
        return source ? hierarchySubtreeKeys(this.forest(), this.parentingKeys(source)) : new Set<EntityKey>();
    });


    protected readonly parentOptions = computed<readonly SearchPickerOption[]>(() => {
        const session = this.parenting();
        if (session?.mode !== 'picker') return [];
        const forest = this.forest();
        const excluded = this.forbiddenParents();
        const roots = session.keys.filter(key => {
            const parent = forest.parents.get(key);
            return parent == null || !excluded.has(parent);
        });
        const firstParent = forest.parents.get(roots[0]);
        const currentParent = roots.every(key => forest.parents.get(key) === firstParent) ? firstParent : undefined;
        const stack = [...(forest.rowChildren.get(null) ?? [])].reverse();
        const options: SearchPickerOption[] = [];
        while (stack.length) {
            const item = stack.pop()!;
            const children = forest.rowChildren.get(item.key) ?? [];
            for (let index = children.length - 1; index >= 0; index--) stack.push(children[index]);
            if (item.kind === 'entity' && !excluded.has(item.entity.key) && item.entity.key !== currentParent) {
                const parent = forest.rowParents.get(item.key);
                const ancestor = parent ? forest.rowParents.get(parent) : null;
                const parentName = parent ? forest.items.get(parent)?.name : 'Scene root';
                const ancestorName = ancestor ? forest.items.get(ancestor)?.name : null;
                const description = ancestorName ? `${ancestorName} / ${parentName}` : parentName;
                options.push({id: item.entity.key, label: item.name, description});
            }
        }
        return options;
    });
    protected readonly parentChoiceName = computed(() => {
        const key = this.parentChoice();
        return key === null || !this.canApplyParent() ? null : this.forest().byKey.get(key)?.name ?? null;
    });
    protected readonly canApplyParent = computed(() => {
        const session = this.parenting();
        const parent = this.parentChoice();
        return session?.mode === 'picker' && parent !== null && this.canReparent(session.child, parent);
    });

    protected readonly drawerConfig: Config<DrawerSettings> = {width: '14rem', minWidth: '8rem'};
    protected readonly contextMenu = inject(ContextMenuService);
    private readonly propAssets = inject(PropAssetSelection, {optional: true});
    private readonly propWorkspace = inject(PropWorkspaceService, {optional: true});
    private readonly editor = inject(EditorService, {optional: true});
    protected readonly canCreate = computed(() => this.creationActions().length > 0 && this.scene().projectOpen && !this.disabled());
    private readonly createMenuBuilder = this.creationMenu(ContextMenuBuilder.create<CreationMenuContext>());
    protected readonly createMenu = () => this.createMenuBuilder.build({contextKey: this.contextKey(), folder: null});
    private readonly entityMenuBuilder = ContextMenuBuilder.create<EntityMenuContext>()
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.select', 'Select')
            .icon('object')
            .enabledWhen(context => this.canUseEntityMenu(context))
            .run(context => {
                this.cancelParenting();
                this.focus(entityHierarchyKey(context.key));
                this.selectionRequested.emit(context.key);
            }).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.rename', 'Rename…')
            .when(() => !!this.editor)
            .enabledWhen(context => this.canUseEntityMenu(context) && this.editor?.snapshot()?.mode === 'edit')
            .run(context => this.beginRename(context.key)).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.ask-agent', 'Ask Agent')
            .icon('agent')
            .enabledWhen(context => this.canUseEntityMenu(context))
            .run(context => this.askAgentRequested.emit(context.key)).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.find-usages', 'Find Usages…')
            .icon('graph')
            .enabledWhen(context => this.canUseEntityMenu(context))
            .run(context => this.usagesRequested.emit(context.key)).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.create-prop', 'Create Prop from Selection…')
            .icon('layers')
            .when(() => !!this.propAssets && !!this.editor?.capabilities()?.component_types?.length)
            .enabledWhen(context => this.canUseEntityMenu(context) &&
                this.editor?.snapshot()?.selection.includes(context.key) === true)
            .run(context => {
                const snapshot = this.editor?.snapshot();
                if (!this.editor || snapshot?.mode !== 'edit' || !snapshot.selection.includes(context.key)) return;
                this.propAssets?.create({workspaceGeneration: this.editor.workspaceGeneration(),
                    sceneId: snapshot.active_scene_id, selection: [...snapshot.selection]});
            }).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.edit-prop-source', 'Edit Prop Source…')
            .icon('object')
            .when(context => !!this.propWorkspace && !!this.linkedSource(context.key))
            .enabledWhen(context => this.canUseEntityMenu(context) &&
                this.propWorkspace?.canOpen() === true && !!this.linkedSource(context.key))
            .run(async context => {
                const source = this.linkedSource(context.key);
                if (source && this.canUseEntityMenu(context)) await this.propWorkspace?.openSource(source);
            }).build())
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.expand-branch', 'Expand Branch')
            .enabledWhen(context => this.canUseEntityMenu(context) && this.canExpandBranch(entityHierarchyKey(context.key)))
            .run(context => this.expandBranch(entityHierarchyKey(context.key))).build())
        .submenu('entity.selection', 'Selection', menu => menu
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.isolate', 'Isolate Selection')
                .icon('locate').shortcut('/')
                .when(context => !!this.isolation?.available() && !this.isolation.active() && this.selection().has(context.key))
                .enabledWhen(context => this.canUseEntityMenu(context) && !!this.isolation?.enabled())
                .run(() => this.isolation?.toggle()).build())
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.restore', 'Exit Isolation')
                .icon('eye').shortcut('/')
                .when(() => !!this.isolation?.available() && this.isolation.active())
                .enabledWhen(context => this.canUseEntityMenu(context) && !!this.isolation?.enabled())
                .run(() => this.isolation?.toggle()).build())
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.select-parent', 'Select Parent')
                .enabledWhen(context => this.canUseEntityMenu(context) && !!this.forest().parents.get(context.key))
                .run(context => {
                    const parent = this.forest().parents.get(context.key);
                    if (parent) this.selectRelated([parent]);
                }).build())
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.select-children', 'Select Children')
                .enabledWhen(context => this.canUseEntityMenu(context) && this.forest().children.has(context.key))
                .run(context => this.selectRelated(
                    this.forest().children.get(context.key)?.map(child => child.key) ?? [],
                )).build()))
        .separator()
        .submenu('entity.parenting', 'Parenting', menu => menu
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.set-parent', 'Make Child Of…')
                .enabledWhen(context => this.canUseEntityMenu(context))
                .run(context => this.beginParenting(context.key)).build())
            .action(ContextActionBuilder.create<EntityMenuContext>('entity.move-to-root', 'Move to Root')
                .enabledWhen(context => this.canUseEntityMenu(context) && this.canDropOnRoot(context.key))
                .run(context => this.requestDropOnRoot(context.key)).build()))
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.move-to-folder', 'Move to Folder…')
            .icon('folder')
            .when(() => this.foldersEnabled())
            .enabledWhen(context => this.canUseEntityMenu(context) && this.canOrganize(this.dragSelection(context.key)))
            .run(context => this.beginMoveObjects(this.dragSelection(context.key))).build())
        .submenu('entity.create', 'Create', items => this.creationMenu(items))
        .separator()
        .action(ContextActionBuilder.create<EntityMenuContext>('entity.delete', 'Delete')
            .icon('trash')
            .destructive()
            .enabledWhen(context => this.canDeleteEntity(context))
            .run(context => this.deleteRequested.emit(context.key)).build());
    private linkedSource(key: EntityKey) {
        const link = this.editor?.snapshot()?.document.entities.find(entity => entity.key === key)?.linked_prefab;
        return link ? {asset_id: link.source.source_id, path: link.source.path,
            name: link.source.path.split('/').at(-1) ?? link.source.path} : null;
    }

    private readonly folderMenuBuilder = ContextMenuBuilder.create<FolderMenuContext>()
        .action(ContextActionBuilder.create<FolderMenuContext>('folder.expand-branch', 'Expand Branch')
            .enabledWhen(context => context.contextKey === this.contextKey() && this.canExpandBranch(folderHierarchyKey(context.id)))
            .run(context => this.expandBranch(folderHierarchyKey(context.id))).build())
        .action(ContextActionBuilder.create<FolderMenuContext>('folder.create', 'New Subfolder…')
            .icon('folder')
            .enabledWhen(context => this.canUseFolderMenu(context))
            .run(context => this.beginFolderEdit({kind: 'create', parent: context.id})).build())
        .action(ContextActionBuilder.create<FolderMenuContext>('folder.rename', 'Rename Folder…')
            .enabledWhen(context => this.canUseFolderMenu(context))
            .run(context => this.editFolder(context.id, 'rename')).build())
        .submenu('folder.color', 'Folder Color', menu => {
            for (const color of Object.keys(folderColors) as (keyof typeof folderColors)[]) {
                menu.action(ContextActionBuilder.create<FolderMenuContext>('folder.color.' + color, color)
                    .icon('folder')
                    .enabledWhen(context => this.canUseFolderMenu(context))
                    .run(context => this.preferences.setColor(context.id, color)).build());
            }
            return menu;
        })
        .action(ContextActionBuilder.create<FolderMenuContext>('folder.move', 'Move Folder…')
            .enabledWhen(context => this.canUseFolderMenu(context))
            .run(context => this.editFolder(context.id, 'move-folder')).build())
        .action(ContextActionBuilder.create<FolderMenuContext>('folder.remove', 'Remove Folder')
            .enabledWhen(context => this.canUseFolderMenu(context))
            .run(context => this.submitFolderEdit({type: 'remove_folder', id: context.id})).build())
        .submenu('folder.create-object', 'Create', items => this.creationMenu(items));
    protected readonly activeItemMenu = (): readonly ContextMenuItem[] => {
        const key = this.activeKey();
        const item = key ? this.forest().items.get(key) : undefined;
        return item ? this.itemMenu(item)() : [];
    };

    protected itemMenu(item: HierarchyItem): () => readonly ContextMenuItem[] {
        const contextKey = this.contextKey();
        return item.kind === 'entity'
            ? () => this.entityMenuBuilder.build({key: item.entity.key, contextKey, folder: null})
            : () => this.folderMenuBuilder.build({id: item.folder.id, contextKey, folder: item.folder.id});
    }

    protected openCreateMenu(button: HTMLButtonElement): void {
        if (!this.canCreate()) return;
        if (this.contextMenu.request()?.owner === button) {
            this.contextMenu.close();
            return;
        }
        const bounds = button.getBoundingClientRect();
        this.contextMenu.open({
            items: this.createMenu(), label: 'Create scene object', x: bounds.left, y: bounds.bottom,
            owner: button, returnFocus: button,
        });
    }

    private creationAction(entry: ObjectMenuEntry) {
        const visible = (context: CreationMenuContext) => this.creationActions().includes(entry.id) &&
            (context.folder === null || allowsFolder(entry));
        const allowed = (context: CreationMenuContext) => visible(context) && this.canCreate() &&
            context.contextKey === this.contextKey() &&
            (context.folder === null || this.canEditFolders() && this.forest().folders.has(context.folder));
        return ContextActionBuilder.create<CreationMenuContext>('hierarchy.' + entry.id, entry.label)
            .when(visible)
            .enabledWhen(allowed)
            .run(context => {
                if (allowed(context)) this.creationRequested.emit({action: entry.id, folder: context.folder});
            })
            .build();
    }

    private creationMenu<T extends CreationMenuContext>(menu: ContextMenuBuilder<T>): ContextMenuBuilder<T> {
        for (const [index, group] of OBJECT_MENU_GROUPS.entries()) {
            if (index > 0) menu.separator();
            for (const entry of group) menu.action(this.creationAction(entry));
        }
        return menu;
    }

    private canUseEntityMenu(context: EntityMenuContext): boolean {
        return context.contextKey === this.contextKey() && this.scene().projectOpen &&
            !this.disabled() && this.forest().byKey.has(context.key);
    }

    protected choose(row: HierarchyRow, event?: MouseEvent | KeyboardEvent): void {
        // The second click still targets this row while the first selection settles.
        if (row.item.kind === 'entity' && event instanceof MouseEvent && event.detail === 2 &&
            !event.altKey && !event.shiftKey && !event.ctrlKey && !event.metaKey && !this.parentingChild()) {
            this.frame(row, event);
            return;
        }
        if (this.disabled() || this.parentPickerOpen()) return;
        this.focus(row.key);
        if (row.item.kind === 'folder') {
            if (!this.parentingChild()) this.setExpanded(row, !row.expanded);
            return;
        }
        const key = row.item.entity.key;
        const child = this.parentingChild();
        if (child) this.requestReparent(child, key);
        else if (event?.shiftKey) this.selectRange(key);
        else if (event?.ctrlKey || event?.metaKey ||
            event instanceof KeyboardEvent && event.key === ' ' && this.foldersEnabled()) this.toggleSelection(key);
        else this.selectSingle(key);
    }

    private canUseFolderMenu(context: FolderMenuContext): boolean {
        return context.contextKey === this.contextKey() &&
            this.canEditFolders() && this.forest().folders.has(context.id);
    }

    constructor() {
        effect(() => {
            const context = this.contextKey();
            const forest = this.forest();
            const selection = this.selectedKeys();
            const selected = selection[0] ?? null;
            const disabled = this.disabled();
            untracked(() => {
                if (this.previousContext !== context) {
                    this.previousContext = context;
                    this.history.clear();
                    this.filtersOpen.set(false);
                    this.rename.set(null);
                    this.previousSelectionIdentity = '';
                    this.collapsed.set(new Set());
                    this.focusKey.set(null);
                    this.scrollTop.set(0);
                    this.clearFilters();
                    this.folderEdit.set(null);
                    this.selectionAnchor = null;
                    this.previousRowParents = new Map();
                    if (this.tree()) this.tree()!.nativeElement.scrollTop = 0;
                    this.cancelParenting();
                }
                this.history.record(selection, forest.byKey);
                const selectedRow = selected ? entityHierarchyKey(selected) : null;
                const ancestors = selectedRow ? hierarchyAncestors(forest, selectedRow) : [];
                const identity = JSON.stringify([context, selected, ancestors]);
                if (selectedRow && forest.items.has(selectedRow) && identity !== this.previousSelectionIdentity) {
                    const next = new Set(this.collapsed());
                    for (const ancestor of ancestors) next.delete(ancestor);
                    this.collapsed.set(next);
                    const focused = this.focusKey();
                    const acceptsFocused = selection.some(key => entityHierarchyKey(key) === focused);
                    if (!acceptsFocused) this.focusKey.set(selectedRow);
                    afterNextRender(() => {
                        if (this.previousSelectionIdentity !== identity) return;
                        const key = this.activeKey();
                        if (key) this.reveal(key);
                    }, {injector: this.injector});
                }
                this.previousSelectionIdentity = identity;
                this.restoreRemovedFocus(forest.items);
                const collapsed = this.collapsed();
                if ([...collapsed].some(key => !forest.items.has(key))) {
                    this.collapsed.set(new Set([...collapsed].filter(key => forest.items.has(key))));
                }
                this.previousRowParents = forest.rowParents;
                if (this.selectionAnchor && !forest.byKey.has(this.selectionAnchor)) this.selectionAnchor = null;
                const parenting = this.parenting();
                if (disabled || parenting?.keys.some(key => !forest.byKey.has(key))) this.cancelParenting();
            });
        });
        afterRenderEffect(onCleanup => {
            const element = this.tree()?.nativeElement;
            if (!element) return;
            const updateHeight = (height: number) => this.viewportHeight.set(Math.max(this.rowHeight(), height || 280));
            updateHeight(element.clientHeight);
            const observer = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(entries => updateHeight(entries[0]?.contentRect.height ?? element.clientHeight));
            observer?.observe(element);
            untracked(() => {
                const key = this.activeKey();
                if (key) this.reveal(key);
            });
            onCleanup(() => observer?.disconnect());
        });
    }

    protected rowId(key: HierarchyKey): string {
        return `${this.treeId}-${encodeURIComponent(key)}`;
    }

    revealEntity(key: EntityKey, {focus = true}: {focus?: boolean} = {}): void {
        const forest = this.forest();
        if (!forest.byKey.has(key)) return;
        const context = this.contextKey();
        this.drawer()?.config.update(config => ({...config, collapsed: false, expanded: true}));
        const collapsed = new Set(this.collapsed());
        const rowKey = entityHierarchyKey(key);
        for (const ancestor of hierarchyAncestors(forest, rowKey)) collapsed.delete(ancestor);
        this.collapsed.set(collapsed);
        this.clearFilters();
        afterNextRender(() => {
            if (context !== this.contextKey() || !this.forest().byKey.has(key)) return;
            if (focus) {
                this.focus(rowKey);
            } else {
                this.focusKey.set(rowKey);
                this.reveal(rowKey);
            }
        }, {injector: this.injector});
    }

    protected scrolled(event: Event): void {
        this.scrollTop.set((event.currentTarget as HTMLElement).scrollTop);
    }

    private canDeleteEntity(context: EntityMenuContext): boolean {
        if (!this.canUseEntityMenu(context)) return false;
        const forest = this.forest();
        return !hierarchyAncestors(forest, entityHierarchyKey(context.key)).some(key => {
            const item = forest.items.get(key);
            return item?.kind === 'entity' && !!item.entity.linked_prefab;
        });
    }

    private frame(row: HierarchyRow, event: MouseEvent): void {
        if (row.item.kind !== 'entity' || this.parentPickerOpen() || this.parentingChild() || this.dragSession() ||
            event.altKey || event.shiftKey || event.ctrlKey || event.metaKey ||
            (event.target instanceof Element && event.target.closest('.disclosure'))) return;
        const key = row.item.entity.key;
        if (this.disabled() && key !== this.selectingForFrame()) return;
        event.stopPropagation();
        this.frameRequested.emit(key);
    }

    protected toggle(event: Event, row: HierarchyRow): void {
        event.preventDefault();
        event.stopPropagation();
        if (this.disabled() || !row.children) return;
        this.setExpanded(row, !row.expanded);
        this.focus(row.key);
    }

    protected collapseAll(): void {
        if (!this.canCollapseAll()) return;
        const forest = this.forest();
        const active = this.activeKey();
        this.collapsed.set(new Set([...forest.rowChildren.keys()].filter(key => key !== null)));
        this.clearFilters();
        const visible = this.rowIndices();
        const target = active && (visible.has(active) ? active :
            hierarchyAncestors(forest, active).find(key => visible.has(key))) || this.activeKey();
        if (!target) return;
        if (this.tree()) {
            this.focus(target);
        } else {
            const context = this.contextKey();
            afterNextRender(() => {
                if (context === this.contextKey() && this.rowIndices().has(target)) this.focus(target);
            }, {injector: this.injector});
        }
    }

    private canExpandBranch(key: HierarchyKey): boolean {
        return this.scene().projectOpen && !this.disabled() && !this.filtering() &&
            this.forest().rowChildren.has(key);
    }

    private expandBranch(key: HierarchyKey): void {
        if (!this.canExpandBranch(key)) return;
        this.collapsed.update(collapsed => expandHierarchyBranch(this.forest(), collapsed, key));
        this.focus(key);
    }

    private setExpanded(row: HierarchyRow, expanded: boolean): void {
        if (this.filtering()) return;
        const next = new Set(this.collapsed());
        if (expanded) next.delete(row.key); else next.add(row.key);
        this.collapsed.set(next);
    }

    protected clearFilters(): void {
        this.search.set('');
        this.typeFilter.set('');
    }

    protected async toggleMesh(event: Event, key: EntityKey, picking: boolean): Promise<void> {
        event.stopPropagation();
        if (this.disabled()) return;
        this.localError.set(null);
        const context = this.contextKey();
        try {
            await this.meshes.toggle(key, picking);
        } catch (error) {
            if (this.contextKey() === context) this.localError.set(String(error));
        }
    }

    private beginRename(key: EntityKey): void {
        const snapshot = this.editor?.snapshot();
        const entity = this.forest().byKey.get(key);
        if (!this.editor || this.disabled() || snapshot?.mode !== 'edit' || !entity) return;
        this.focus(entityHierarchyKey(key));
        this.localError.set(null);
        this.rename.set({key, name: entity.name, generation: this.editor.workspaceGeneration(), scene: snapshot.active_scene_id});
        afterNextRender(() => {
            const input = this.nameInput()?.nativeElement;
            input?.focus();
            input?.select();
        }, {injector: this.injector});
    }

    protected renameKey(event: KeyboardEvent, name: string): void {
        event.stopPropagation();
        if (event.isComposing || !['Escape', 'Enter'].includes(event.key)) return;
        event.preventDefault();
        if (event.key === 'Escape') this.rename.set(null);
        else void this.finishRename(name);
        this.tree()?.nativeElement.focus({preventScroll: true});
    }

    protected async finishRename(value: string): Promise<void> {
        const edit = this.rename();
        this.rename.set(null);
        const name = value.trim();
        if (!edit || !this.editor || this.disabled() || name === edit.name) return;
        if (!name || new TextEncoder().encode(name).length > 1024 || /[\x00-\x1f\x7f]/.test(name)) {
            this.localError.set('Enter a name of up to 1024 bytes without control characters.');
            return;
        }
        const editor = this.editor;
        const apply = async () => {
            const snapshot = editor.snapshot();
            if (editor.workspaceGeneration() !== edit.generation || snapshot?.active_scene_id !== edit.scene ||
                snapshot.mode !== 'edit') return;
            if (snapshot.document.entities.find(entity => entity.key === edit.key)?.name !== edit.name) {
                throw new Error('This object changed. Check its name and try again.');
            }
            await editor.execute(CommandBuilder.rename(edit.key, name), edit.generation, snapshot.revision);
        };
        try {
            if (!this.editing) await apply();
            else if (!await this.editing.withCommittedEdit(apply)) {
                this.localError.set(this.editing.error() ?? 'Finish the current edit and try again.');
            }
        } catch (error) {
            this.localError.set(String(error));
        }
    }

    protected keydown(event: KeyboardEvent): void {
        if (this.disabled() || this.parentPickerOpen() || event.isComposing) return;
        if (this.parentingChild() || this.dragSession()) event.stopPropagation();
        const rows = this.rows();
        const index = this.activeKey() ? this.rowIndices().get(this.activeKey()!) ?? 0 : 0;
        const row = rows[index];
        if (!row) return;
        const move = (next: number) => this.moveKeyboardFocus(
            rows[Math.max(0, Math.min(rows.length - 1, next))].key, event, row,
        );
        switch (event.key) {
            case 'ArrowDown':
                event.preventDefault();
                move(index + 1);
                break;
            case 'ArrowUp':
                event.preventDefault();
                move(index - 1);
                break;
            case 'Home':
                event.preventDefault();
                move(0);
                break;
            case 'End':
                event.preventDefault();
                move(rows.length - 1);
                break;
            case 'ArrowRight':
                event.preventDefault();
                if (row.children && !row.expanded) this.setExpanded(row, true);
                else if (row.children && rows[index + 1]?.parent === row.key) move(index + 1);
                break;
            case 'ArrowLeft':
                event.preventDefault();
                if (row.children && row.expanded) this.setExpanded(row, false);
                else if (row.parent) this.moveKeyboardFocus(row.parent, event, row);
                break;
            case 'Enter':
            case ' ':
                event.preventDefault();
                this.choose(row, event);
                break;
            case 'Escape':
                event.preventDefault();
                if (this.parentingChild() || this.dragSession()) {
                    const dragged = this.dragSession();
                    this.cancelParenting();
                    this.status.set(dragged ? 'Drag cancelled.' : 'Parenting cancelled.');
                } else if (this.filtering()) this.clearFilters();
                break;
            case 'F2':
            case 'Delete':
                if (event.key === 'F2' && row.item.kind === 'entity' && this.editor) {
                    event.preventDefault();
                    event.stopPropagation();
                    this.beginRename(row.item.entity.key);
                    break;
                }
                if (row.item.kind === 'folder' && this.canEditFolders()) {
                    event.preventDefault();
                    event.stopPropagation();
                    if (event.key === 'F2') this.editFolder(row.item.folder.id, 'rename');
                    else this.submitFolderEdit({type: 'remove_folder', id: row.item.folder.id});
                }
                break;
            default:
                if (event.key.length !== 1 || event.ctrlKey || event.metaKey || event.altKey || !event.key.trim()) return;
                event.preventDefault();
                this.typeahead = event.timeStamp - this.typeaheadTime > 700 ? event.key : this.typeahead + event.key;
                this.typeaheadTime = event.timeStamp;
                const query = /^([\s\S])\1+$/.test(this.typeahead) ? event.key : this.typeahead;
                for (let offset = 1; offset <= rows.length; offset++) {
                    const candidate = rows[(index + offset) % rows.length];
                    if (candidate.item.name.toLocaleLowerCase().startsWith(query.toLocaleLowerCase())) {
                        this.focus(candidate.key, true);
                        break;
                    }
                }
        }
    }

    protected beginParenting(key?: EntityKey): void {
        const child = key === undefined ? this.primary() : this.forest().byKey.get(key);
        if (!child || this.disabled() || !this.scene().projectOpen) return;
        this.folderEdit.set(null);
        this.dragEnded();
        this.parenting.set({
            child: child.key,
            keys: this.batchParentingEnabled() ? [...this.dragSelection(child.key)] : [child.key],
            context: this.contextKey(),
            mode: 'picker',
        });
        this.parentChoice.set(null);
        this.localError.set(null);
        this.status.set(null);
        this.keepWorld.set(true);
    }

    protected pickParent(key: EntityKey): void {
        const session = this.parenting();
        if (session?.mode === 'picker' && this.canReparent(session.child, key)) this.parentChoice.set(key);
    }

    protected applyParent(): void {
        const session = this.parenting();
        const parent = this.parentChoice();
        if (session?.mode === 'picker' && parent !== null) this.requestReparent(session.child, parent);
    }

    protected pickParentInHierarchy(): void {
        const session = this.parenting();
        if (session?.mode !== 'picker' || session.context !== this.contextKey() || this.disabled()) return;
        this.parenting.set({...session, mode: 'tree'});
        this.status.set(`Choose a parent for ${this.parentingName()}, then press Enter. Escape cancels.`);
    }

    protected cancelParentPicker(): void {
        if (this.parentPickerOpen()) this.cancelParenting();
    }

    protected parentPickerClosed(): void {
        const session = this.parenting();
        if (session?.mode === 'tree' && session.context === this.contextKey()) {
            this.focus(entityHierarchyKey(session.child));
        }
    }

    protected moveToRoot(): void {
        const key = this.parentingChild() ?? this.primary()?.key;
        if (key) this.requestDropOnRoot(key);
    }

    protected setKeepWorld(event: Event): void {
        if (event.target instanceof HTMLInputElement) this.keepWorld.set(event.target.checked);
    }

    protected cancelParenting(): void {
        this.parenting.set(null);
        this.parentChoice.set(null);
        this.dragEnded();
        this.localError.set(null);
        this.status.set(null);
    }

    protected canDrag(item: HierarchyItem): boolean {
        if (this.disabled() || this.parentPickerOpen() || !this.scene().projectOpen) return false;
        return item.kind === 'entity' ? this.forest().byKey.has(item.entity.key)
            : this.canEditFolders() && this.forest().folders.has(item.folder.id);
    }

    protected dragStarted(event: DragEvent, item: HierarchyItem): void {
        if (!event.dataTransfer || !this.canDrag(item)) {
            event.preventDefault();
            return;
        }
        this.folderEdit.set(null);
        this.parenting.set(null);
        this.parentChoice.set(null);
        this.keepWorld.set(true);
        this.localError.set(null);
        const context = this.contextKey();
        this.dragSession.set(item.kind === 'folder'
            ? {context, rowKey: item.key, kind: 'folder', id: item.folder.id}
            : {
                context, rowKey: item.key, kind: 'entity', key: item.entity.key,
                roots: [...this.dragSelection(item.entity.key)]
            });
        event.dataTransfer.effectAllowed = 'move';
        event.dataTransfer.setData(HIERARCHY_DRAG_TYPE, item.key);
        if (item.kind === 'folder') {
            this.status.set('Drop onto another folder or Scene root to move this folder.');
        } else {
            this.status.set(this.foldersEnabled()
                ? 'Drop scene root objects onto a folder, or drop an object onto another object to parent it.'
                : 'Drop onto an entity to parent it, or onto Scene root to remove its parent.');
        }
    }

    protected dragEnded(): void {
        if (this.dragSession()) this.status.set(null);
        this.dragSession.set(null);
        this.dropTarget.set(null);
    }

    protected dragOver(event: DragEvent, item: HierarchyItem | null): void {
        const drag = this.dragSession();
        if (!drag || drag.context !== this.contextKey() || this.disabled()) return;
        const target = item?.key ?? null;
        let valid: boolean;
        if (drag.kind === 'folder') {
            valid = item?.kind !== 'entity' && this.canEditFolders() && this.canMoveFolder(drag.id, item?.folder.id ?? null);
        } else if (item === null) {
            valid = this.canDropOnRoot(drag.key, drag.roots);
        } else if (item.kind === 'folder') {
            valid = this.canEditFolders() && this.canOrganize(drag.roots, item.folder.id);
        } else {
            valid = this.canReparent(drag.key, item.entity.key);
        }
        if (valid) {
            event.preventDefault();
            event.stopPropagation();
            if (event.dataTransfer) event.dataTransfer.dropEffect = 'move';
        }
        const previous = this.dropTarget();
        if (previous?.key !== target || previous?.valid !== valid) this.dropTarget.set({key: target, valid});
    }

    protected dropped(event: DragEvent, item: HierarchyItem | null): void {
        const drag = this.dragSession();
        if (!drag || drag.context !== this.contextKey() || this.disabled()) return;
        event.preventDefault();
        event.stopPropagation();
        const sameSession = event.dataTransfer?.getData(HIERARCHY_DRAG_TYPE) === drag.rowKey;
        this.dragEnded();
        if (!sameSession) return;
        if (drag.kind === 'folder') {
            if (item?.kind !== 'entity') {
                this.submitFolderEdit({type: 'move_folder', id: drag.id, parent: item?.folder.id ?? null});
            }
        } else if (item === null) {
            this.requestDropOnRoot(drag.key, drag.roots);
        } else if (item.kind === 'entity') {
            this.requestReparent(drag.key, item.entity.key);
        } else {
            this.submitFolderEdit({type: 'move_roots_to_folder', roots: drag.roots, folder: item.folder.id});
        }
    }

    protected isDropTarget(key: HierarchyKey | null): boolean {
        return this.dropTarget()?.key === key;
    }

    protected dragLeft(event: DragEvent): void {
        if (event.currentTarget instanceof Element && event.relatedTarget instanceof Node && event.currentTarget.contains(event.relatedTarget)) return;
        this.dropTarget.set(null);
    }

    protected createFolder(): void {
        const key = this.activeKey();
        const item = key ? this.forest().items.get(key) : undefined;
        this.beginFolderEdit({kind: 'create', parent: item?.kind === 'folder' ? item.folder.id : null});
    }

    protected moveSelectionToFolder(): void {
        this.beginMoveObjects(this.selectedKeys());
    }

    protected closeFolderEdit(): void {
        this.folderEdit.set(null);
        const active = this.activeKey();
        if (active) this.focus(active);
        else this.newFolder()?.nativeElement.focus();
    }

    protected submitFolderEdit(command: HierarchyFolderCommand): void {
        if (!this.canEditFolders()) return;
        const folders = this.forest().folders;
        switch (command.type) {
            case 'create_folder':
                if (command.parent !== null && !folders.has(command.parent)) return;
                break;
            case 'rename_folder':
            case 'remove_folder':
                if (!folders.has(command.id)) return;
                break;
            case 'move_folder':
                if (!this.canMoveFolder(command.id, command.parent)) return;
                break;
            case 'move_roots_to_folder':
                if (!this.canOrganize(command.roots, command.folder)) return;
                break;
        }
        if (this.folderEdit()) this.closeFolderEdit();
        this.localError.set(null);
        this.status.set(null);
        this.folderRequested.emit(command);
    }

    private canEditFolders(): boolean {
        return this.foldersEnabled() && this.scene().projectOpen && !this.disabled();
    }

    private beginFolderEdit(edit: FolderEdit): void {
        if (!this.canEditFolders()) return;
        this.cancelParenting();
        this.folderEdit.set(edit);
    }

    private beginMoveObjects(roots: readonly EntityKey[]): void {
        if (this.canOrganize(roots)) this.beginFolderEdit({kind: 'move-objects', roots: [...roots]});
    }

    private editFolder(id: FolderId, kind: 'move-folder' | 'rename'): void {
        const folder = this.forest().folders.get(id);
        if (folder) {
            this.focus(folderHierarchyKey(id));
            this.beginFolderEdit({kind, id, name: folder.name});
        }
    }

    private canMoveFolder(id: FolderId, target: FolderId | null): boolean {
        const forest = this.forest();
        const source = forest.folders.get(id);
        if (!source || (source.parent ?? null) === target || id === target) return false;
        return target === null || forest.folders.has(target) &&
            !hierarchyAncestors(forest, folderHierarchyKey(target)).includes(folderHierarchyKey(id));
    }

    private dragSelection(key: EntityKey): readonly EntityKey[] {
        return this.selection().has(key) ? this.selectedKeys() : [key];
    }

    private canOrganize(roots: readonly EntityKey[], folder?: FolderId | null): boolean {
        const {byKey, folders, membership} = this.forest();
        if (!roots.length || !roots.every(key => {
            const entity = byKey.get(key);
            return entity !== undefined && (entity.parent ?? null) === null;
        })) return false;
        if (folder === undefined) return folders.size > 0;
        if (folder !== null && !folders.has(folder)) return false;
        return roots.some(key => (membership.get(key) ?? null) !== folder);
    }

    private canDropOnRoot(key: EntityKey, roots = this.dragSelection(key)): boolean {
        return this.canReparent(key, null) || this.canEditFolders() && this.canOrganize(roots, null);
    }

    private requestDropOnRoot(key: EntityKey, roots = this.dragSelection(key)): void {
        if (this.canEditFolders() && this.canOrganize(roots, null)) {
            this.submitFolderEdit({type: 'move_roots_to_folder', roots, folder: null});
        } else {
            this.requestReparent(key, null);
        }
    }

    private restoreRemovedFocus(items: ReadonlyMap<HierarchyKey, HierarchyItem>): void {
        let focus = this.focusKey();
        const seen = new Set<HierarchyKey>();
        while (focus && !items.has(focus) && !seen.has(focus)) {
            seen.add(focus);
            focus = this.previousRowParents.get(focus) ?? null;
        }
        this.focusKey.set(focus && items.has(focus) ? focus : null);
    }

    private moveKeyboardFocus(key: HierarchyKey, event: KeyboardEvent, previous: HierarchyRow): void {
        const item = this.forest().items.get(key);
        if (event.shiftKey && item?.kind === 'entity' && !this.parentingChild()) {
            if (!this.selectionAnchor && previous.item.kind === 'entity') {
                this.selectionAnchor = previous.item.entity.key;
            }
            this.focus(key);
            this.selectRange(item.entity.key);
        } else {
            this.focus(key, !event.ctrlKey && !event.metaKey && !event.shiftKey);
        }
    }

    private selectSingle(key: EntityKey): void {
        this.selectionAnchor = key;
        this.selectionRequested.emit(key);
    }

    protected navigateSelection(direction: 'previous' | 'next'): void {
        if (this.disabled()) return;
        const keys = this.history.request(direction);
        if (keys) this.selectRelated(keys);
    }

    protected applyFilter(filter: HierarchyFilter): void {
        this.search.set(filter.query);
        this.typeFilter.set(filter.type);
        this.scrollTop.set(0);
        if (this.tree()) this.tree()!.nativeElement.scrollTop = 0;
        this.filtersOpen.set(false);
        this.searchBox()?.nativeElement.focus();
    }

    protected recallGroup(keys: readonly EntityKey[]): void {
        if (this.disabled() || !keys.length || keys.length > this.preferences.selectionLimit()) return;
        this.filtersOpen.set(false);
        this.selectRelated(keys);
    }

    private selectRelated(keys: readonly EntityKey[]): void {
        const primary = keys[0];
        if (!primary) return;
        this.cancelParenting();
        this.revealEntity(primary);
        this.selectionAnchor = primary;
        this.selectionSetRequested.emit(keys);
    }

    private toggleSelection(key: EntityKey): void {
        this.selectionAnchor = key;
        const selected = this.selectedKeys();
        this.selectionSetRequested.emit(
            this.selection().has(key) ? selected.filter(candidate => candidate !== key) : [...selected, key],
        );
    }

    private selectRange(key: EntityKey): void {
        const anchor = this.selectionAnchor ? this.rowIndices().get(entityHierarchyKey(this.selectionAnchor)) : undefined;
        const destination = this.rowIndices().get(entityHierarchyKey(key));
        if (anchor === undefined || destination === undefined) {
            this.selectSingle(key);
            return;
        }
        const selected = this.rows().slice(Math.min(anchor, destination), Math.max(anchor, destination) + 1);
        if (anchor > destination) selected.reverse();
        this.selectionSetRequested.emit(selected.flatMap(row => row.item.kind === 'entity' ? [row.item.entity.key] : []));
    }

    protected dismissError(): void {
        if (this.localError()) {
            this.editing?.dismissError(this.localError());
            this.localError.set(null);
        } else this.actionErrorDismissed.emit();
    }

    focusSearch(): void {
        const drawer = this.drawer();
        if (drawer && (drawer.collapsed() || !drawer.isExpanded())) {
            drawer.config.update(config => ({...config, collapsed: false, expanded: true}));
        }
        afterNextRender(() => this.searchBox()?.nativeElement.focus({preventScroll: true}), {injector: this.injector});
    }

    private focus(key: HierarchyKey, select = false): void {
        this.focusKey.set(key);
        this.reveal(key);
        this.tree()?.nativeElement.focus({preventScroll: true});
        const item = this.forest().items.get(key);
        if (select && !this.parentingChild() && item?.kind === 'entity') this.selectSingle(item.entity.key);
    }

    private reveal(key: HierarchyKey): void {
        const index = this.rowIndices().get(key);
        const element = this.tree()?.nativeElement;
        if (index === undefined || !element) return;
        // Status text can shrink the rendered tree before its resize notification arrives.
        const height = element.clientHeight || this.viewportHeight();
        const current = element.scrollTop;
        const next = hierarchyScrollTop(index, this.rowHeight(), current, height);
        if (next !== current) element.scrollTop = next;
        this.scrollTop.set(element.scrollTop);
    }

    private canReparent(key: EntityKey, parent: EntityKey | null): boolean {
        const session = this.parenting();
        if (this.disabled() || !this.scene().projectOpen ||
            (session?.child === key && session.context !== this.contextKey())) return false;
        const forest = this.forest();
        const keys = this.parentingKeys(key);
        const changed = keys.find(candidate => forest.parents.get(candidate) !== parent);
        if (changed === undefined || keys.some(candidate => !forest.byKey.has(candidate))) return false;
        if (parent === null) return true;
        const excluded = this.draggedEntityKey() === key || session?.child === key
            ? this.forbiddenParents() : hierarchySubtreeKeys(forest, keys);
        return canReparentEntity(forest, changed, parent, candidate => excluded.has(candidate));
    }

    private parentingKeys(key: EntityKey): readonly EntityKey[] {
        const session = this.parenting();
        if (session?.child === key) return session.keys;
        return this.batchParentingEnabled() ? this.dragSelection(key) : [key];
    }

    private requestReparent(key: EntityKey, parent: EntityKey | null): void {
        if (this.disabled()) return;
        if (!this.canReparent(key, parent)) {
            this.localError.set(this.forest().parents.get(key) === parent ? 'This entity already has that parent.' : 'An entity cannot be parented beneath itself or its descendants.');
            return;
        }
        this.localError.set(null);
        const keepWorld = this.parentingChild() !== key || this.keepWorld();
        const keys = this.parentingKeys(key);
        this.parenting.set(null);
        this.parentChoice.set(null);
        this.reparentRequested.emit(this.batchParentingEnabled()
            ? {key, parent, keys, keepWorld}
            : {key, parent});
        this.status.set(keepWorld ? 'Parent change requested. The world pose will be preserved.'
            : 'Parent change requested. The local transform will be preserved.');
    }
}
