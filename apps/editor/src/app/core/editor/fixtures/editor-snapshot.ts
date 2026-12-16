import type {EditorSnapshot} from '../editor.models';

export function snapshot(revision: number): EditorSnapshot {
    return {
        revision,
        scene_revision: revision,
        selection: [],
        mode: 'edit',
        paused: false,
        dirty: false,
        project_dirty: false,
        active_scene_id: 'main',
        scenes: [{id: 'main', asset_path: 'scenes/main.json', loaded: true, dirty: false}],
        project: {
            schema_version: 1,
            name: 'Service fixture',
            scenes: [{id: 'main', asset_path: 'scenes/main.json'}],
            startup_scene_id: 'main',
            fixed_hz: 60,
            max_catchup_steps: 8,
            behaviors: [],
            behavior_definitions: [],
        },
        can_undo: false,
        can_redo: false,
        transaction: null,
        snap: {enabled: false, translation: 0.25, rotation_radians: Math.PI / 12, scale: 0.1},
        document: {
            schema_version: 1,
            entities: [],
            bindings: {},
            lights: [],
            camera: {
                position: [0, 0, 3],
                yaw: 0,
                pitch: 0,
                vertical_fov: 1,
                near: 0.1,
                far: 100,
            },
        },
    };
}
