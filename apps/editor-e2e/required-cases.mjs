// Exact titles keep a newly skipped, renamed, or accidentally unregistered case from passing the gate.
const sceneRightClick = 'Native Scene right-click creates a primitive at the work-plane point and right-drag stays in the viewport';
const surfaceSnap = 'Native Surface Snap seats the moved cube and the magnet uses the toolbar step';
const animationClip = 'Animation edits, previews, saves, and reopens an authored clip';

export const coreCases = {
    'release-profile.test.mjs': [
        'The installed profile creates, plays, and exports a project using its bundled Player',
    ],
    'crossroads.test.mjs': [
        'Crossroads validates game and story tasks, plays the expedition and runs the exported Player offline',
    ],
    'project-plan.test.mjs': [
        'New project opens the chosen top-down setup for review and plays with a companion',
        'Plan a survival village, review the generated world and player, run gameplay checks and export',
    ],
    'authoring.test.mjs': [
        'New Scene creates, opens and saves a blank scene',
        'A detached Assets window keeps Angular state and docks on close',
        'Assets renders model thumbnails and switches to a compact list',
        'Assets and workspace actions fit a narrow Editor window',
        'Hierarchy and Inspector track selection, creation, rename, Undo and parenting',
        'Inspector numeric edits keep focus across native preview and commit',
        'An existing visual clip reopens by identity from Animation and Assets',
        'Long scene names remain readable and selectable with the keyboard',
        'Material Graph edit review stays visible and restores focus in a short window',
        'Maximize Scene expands the native viewport and restores the ordinary docks',
        'Windows Back and Forward traverse Assets and workspace views without leaving the Editor',
        'Cold startup creates a project without leaving the setup screen in Back history',
        'Right-clicking empty workspace chrome offers creation and project actions',
        'Editor Back returns to the previous scene and reviews unsaved edits',
        'Save Scene follows the current scene and surfaces a conflict with the Inspector hidden',
    ],
    'workspace-layout.test.mjs': [
        'Scene keeps its working area and restores a named dock layout after reload',
    ],
    'workspace-search.test.mjs': [
        'Search reveals assets and recalls a named native Scene camera after reload',
    ],
    'native-viewport.test.mjs': [
        'Native viewport picks geometry, drags a visible X handle, and undoes the edit',
        sceneRightClick,
        'Scene diagnostics find a suspended mesh and cycle surface views without editing the scene',
        'Hierarchy mesh controls hide geometry and let native picks pass through locked meshes',
        'Escape dismisses the native Scene menu and returns keyboard focus to the viewport',
        surfaceSnap,
    ],
    'viewport-popovers.test.mjs': [
        'Particle Designer keeps the Scene geometry and native viewport stable during preview',
        'Floating Scene tools clip only their footprints, steer the native camera and restore placement',
        'Dropdowns keep the native scene visible and preserve modal and click behavior',
        'Stock Play advances simulation ticks with the Layout popover open',
    ],
    'terrain-authoring-qualification.test.mjs': [
        'World Map routes two cell bounds to persistent terrain, which keeps its tint and sculpt after reopen',
        'Native terrain tools create, sculpt and paint a shared seam and export its selected revisions',
    ],
    'game-ui.test.mjs': [
        'Game UI authoring saves, mounts in native Play, and exports a HUD',
        'Save All validates a Controls Graph, writes its connections and preserves external edits',
        'HUD layout tools keep live offsets, child layers, and context actions usable',
        'Native pause and resume wake the Editor before stopping Play from the toolbar',
    ],
    'game-builder.test.mjs': [
        'Game Builder creates a playable FPS, saves a blueprint and exports a standalone game without authoring files',
    ],
    'world-builder.test.mjs': [
        'World Builder protects equivalent sphere footprints and permits an offset trigger',
        'World Builder draws the Crossroads river before Apply and preserves it in the exported Player',
    ],
    'workflow-animation.test.mjs': [
        animationClip,
        'Animator rebinds a changed clip and follows a live transition',
    ],
    'workflow-particles.test.mjs': [
        'Particle Designer recovers from an invalid sprite and saves settings across reopen',
    ],
    'workflow-assets.test.mjs': [
        'Assets imports a GLB through the picker and the Scene duplicates and deletes with Undo',
    ],
    'workflow-material-prop.test.mjs': [
        'Material Graph reports a missing connection and persists the compiled Base Color',
        'Linked Prop placement snaps, cancels, and keeps source identity across Undo, Redo, and reopen',
    ],
    'workflow-save-export.test.mjs': [
        'Save Scene protects a new local player and Save All recovers from a failed manifest write',
        'Save All writes an independent Animator during a scene conflict and retries the retained scene',
        'Project Export Game uses the native folder picker and runs the bundled Player without the source',
    ],
    'project-export-host.test.mjs': [
        'Editor configures, exports and launches a project-owned native host with regular and fresh profiles',
    ],
};

const foregroundCases = {
    'native-viewport.test.mjs': [sceneRightClick, surfaceSnap],
    'workflow-animation.test.mjs': [animationClip],
    'runtime-additive-scene.test.mjs': [
        'Authored additive controls load and unload in Editor Play and the exported Player',
    ],
    'animated-region-qualification.test.mjs': [
        'Editor and independent Player resume the native region pose and keep a grounded route within residency limits',
        'Streamed Gate B replays one grounded route with resumed animation and compares native visibility',
    ],
    'architectural-gate-qualification.test.mjs': [
        'Architectural Gate B measures a reusable threshold, compares its study cameras, and replays its independent export',
    ],
    'biome-authoring-qualification.test.mjs': [
        'Native biome rules regenerate two cells and keep a promoted plant through reopening and independent export',
    ],
    'collider-qualification.test.mjs': [
        'Inspector-authored arch and rotated wall survive save, reopening, and exported Player replay',
        'Baked mesh arch and convex wall agree in Editor Play and an exported Player',
    ],
    'environment-acoustics-qualification.test.mjs': [
        'Native environment phases and room acoustics survive authoring and independent Player export',
    ],
    'living-environment-gate-qualification.test.mjs': [
        'Living Environment Gate B walks from a dry acoustic room to an animated outdoor PBR and fog scene before weather cues',
    ],
    'pbr-material-qualification.test.mjs': [
        'Native material Inspector, masked PBR, and filtered texture detail match the exported Player',
    ],
    'playtest-qualification.test.mjs': [
        'A recorded two-scene Playtest replays in Editor and Player and compares an authored revision',
    ],
    'rural-settlement-qualification.test.mjs': [
        'Gate B rural settlement authors terrain, water and seeded vegetation and repeats the grounded route in Player',
    ],
    'terrain-authoring-qualification.test.mjs': [
        'Installed Player walks over a terrain seam and bridge before a steep slope blocks the route',
    ],
    'timeline-qualification.test.mjs': [
        'A saved four-track Timeline plays in Editor Play and an independent Windows Player',
    ],
    'water-authoring-qualification.test.mjs': [
        'Native water tools preserve authored recipes and show flow only on the moving river in Editor and Player',
    ],
    'world-creation-qualification.test.mjs': [
        'a new partitioned project can paint, author trails, review edits, replay, save, reopen and export',
    ],
};

export function requiredCases(suite, demo) {
    if (suite === 'Foreground') return structuredClone(foregroundCases);
    const result = structuredClone(coreCases);
    if (demo) {
        result['viewport-popovers.test.mjs'].push('Play advances through the Cinder Oath intro with the Layout popover open');
    }
    if (suite === 'Release') {
        result['authoring-soak.test.mjs'] = [
            'Windows Editor keeps scene, asset, and Play state coherent across repeated authoring cycles',
        ];
    }
    return result;
}
