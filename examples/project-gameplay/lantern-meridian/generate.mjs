// node examples/project-gameplay/lantern-meridian/generate.mjs <new-project-directory>
import {screens} from './screens.mjs';
import {createHash} from 'node:crypto';
import {cpSync, mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {join, resolve} from 'node:path';

export const name = 'Lantern Meridian';
const gold = [1, .61, .12], brass = [.49, .23, .07], ink = [.041, .055, .11];
const cyan = [.08, .85, .87], steel = [.16, .23, .32], moss = [.08, .23, .13];
const lens = {near: .06, far: 80, vertical_fov: 1.02};
const cubeId = '38a82320-a9bd-49bb-8a18-6e7c7738225d';
const sparkId = 'a184402c-a814-4675-ad34-e1605eed0b37';

// Short filtered-noise spark. The same event position drives both sound and particles.
function sparkClip() {
    const frames = 4800;
    const wav = Buffer.alloc(44 + frames * 2);
    wav.write('RIFF');
    wav.writeUInt32LE(wav.length - 8, 4);
    wav.write('WAVEfmt ', 8);
    wav.writeUInt32LE(16, 16);
    wav.writeUInt16LE(1, 20);
    wav.writeUInt16LE(1, 22);
    wav.writeUInt32LE(16000, 24);
    wav.writeUInt32LE(32000, 28);
    wav.writeUInt16LE(2, 32);
    wav.writeUInt16LE(16, 34);
    wav.write('data', 36);
    wav.writeUInt32LE(2 * frames, 40);
    let seed = 376, filtered = 0;
    for (let i = 0; i < frames; i++) {
        seed = (Math.imul(1664525, seed) + 1013904223) >>> 0;
        const t = i / frames;
        filtered += (.7 - .62 * t) * (seed / 2147483648 - 1 - filtered);
        wav.writeInt16LE(Math.round(24000 * filtered * Math.min(1, i / 45) * (1 - t) ** 4), 44 + i * 2);
    }
    return wav;
}

function component(kind, data) {
    return {id: kind, schema_version: 1, enabled: true, data: {kind, ...data}};
}

function object(key, position, scale, components, rotation = [0, 0, 0]) {
    return {key, name: key.replaceAll('-', ' '), transform: {position, scale, rotation}, components};
}

function body(half_extents, sensor = false) {
    return component('collider', {collider: {
        kind: 'box', half_extents, offset: [0, 0, 0], interaction: {sensor, layers: 1, mask: 1}
    }});
}

function block(key, position, scale, color, solid = false, rotation) {
    const mesh = component('mesh_renderer', {model_path: 'models/cube.glb', asset_id: cubeId,
        material: {base_color_factor: [...color, 1]}});
    return object(key, position, scale, solid ? [mesh, body([.5, .5, .5])] : [mesh], rotation);
}

function chamber(id, floor, sky, objects) {
    const firstPerson = id !== 'observatory';
    const entities = [block('floor', [0, -.12, 0], [14, .24, 14], floor, true)];
    const event = {woodland: 'gather', workshop: 'chime', observatory: 'kindle'}[id];
    entities.push(object('spark', [0, 0, 0], [1, 1, 1], [component('audio_source', {settings: {
        clip: {asset: sparkId}, gain: .6, loop: false, playback: 'on_event', bus: 'effects',
        spatial: {mode: 'spatial', near: 3, far: 16}, event: {kind: 'project_event', name: event}
    }})]));
    if (id === 'woodland') {
        entities.push(object('ward-pulse', [0, 0, 0], [1, 1, 1], [component('audio_source', {settings: {
            clip: {asset: sparkId}, gain: .28, loop: false, playback: 'on_event', bus: 'effects',
            spatial: {mode: 'spatial', near: 2, far: 8}, event: {kind: 'project_event', name: 'strike'}
        }})]));
        entities.push(object('footfalls', [0, 0, 0], [1, 1, 1], [component('audio_source', {settings: {
            clip: {asset: sparkId}, gain: .08, loop: false, playback: 'on_event', bus: 'effects',
            spatial: {mode: 'spatial', near: 2, far: 8},
            event: {kind: 'footstep', actor: 'walker', surface: 'floor', step_cm: 80}
        }})]));
    }
    if (firstPerson) {
        if (id === 'workshop') entities.push(object('workshop-door', [0, .901, 4], [1, 1, 1], []));
        entities.push(object('walker', [id === 'workshop' ? -3 : 0, .901, 4], [1, 1, 1], [
            body([.3, .9, .3]),
            component('character_controller', {settings: {
                walk_speed: 4, ground_acceleration: 30, air_acceleration: 8, gravity: 20,
                max_fall_speed: 30, jump_speed: 5, ground_probe: .02, step_height: .25,
                coyote_ticks: 5, jump_buffer_ticks: 5, jump_action: 'jump',
                crouch: {action: 'duck', height: 1, speed: 2}
            }}),
            component('player_controller', {settings: {
                local: true, input: {kind: 'project_default'}, space: 'camera_relative'
            }})
        ]));
        for (const side of [-1, 1]) {
            const x = id === 'woodland' ? 2.25 : 3.5;
            entities.push(block('rail-' + side, [side * x, 1.2, 0], [.35, 2.4, 14], floor, true));
            entities.push(block('bound-' + side, [0, 1.8, side * 6.7], [14, 3.6, .45], sky, true));
        }
    }
    return {
        schema_version: 1, bindings: {}, entities: [...entities, ...objects],
        camera: firstPerson
            ? {...lens, position: [0, 1.62, 4], yaw: 0, pitch: 0, first_person: {
                target: 'walker', eye_offset: [0, .72, 0], bob_sway: .012, bob_height: .016
            }}
            : {...lens, position: [0, 2.4, 6], yaw: 0, pitch: 0},
        environment: {ambient_linear: [.64, .68, .8]},
        lights: [{key: 'sun', name: 'Last light', kind: 'directional', position: [0, 0, 0],
            direction: [-.25, -1, -.45], color: [1, .88, .74], intensity: 1.6, range: 30}],
    };
}

function woodland() {
    const objects = [
        block('west-ward', [-1.65, 1.35, 2.2], [.34, .34, .34], cyan, false, [.7, .4, .7]),
        block('east-ward', [1.65, .65, -1.2], [.34, .34, .34], cyan, false, [.7, .4, .7]),
        object('west-field', [0, .9, 2.2], [1, 1, 1], [body([2, 1, .55], true)]),
        object('east-field', [0, .9, -.45], [1, 1, 1], [body([2, 1, .45], true)]),
        block('fallen-trunk', [0, 1.98, .9], [4.2, 1.6, 1], [.31, .13, .055], true),
        block('rind', [0, 1.24, 1.42], [4.18, .07, .05], gold),
        block('ember', [0, .71, -1.7], [.38, .38, .38], gold, false, [.55, .2, .73]),
        object('pickup', [0, .9, -1.7], [1, 1, 1], [body([2, 1, .75], true)]),
        block('arch', [0, 2.15, -5.15], [2.6, .3, .4], brass),
    ];
    for (const side of [-1, 1]) {
        objects.push(block('torch-' + side, [side, 1, -5.15], [.28, 2, .32], brass));
        for (let i = 0; i < 6; i++) {
            const x = side * (2.35 + .35 * (i % 2)), z = 4 - 1.85 * i;
            objects.push(block('bark-' + side + '-' + i, [x, 2, z], [.52, 4, .5], brass));
            for (let layer = 0; layer < 3; layer++) {
                const span = 2.7 - layer * .55;
                objects.push(block('pine-' + side + '-' + i + '-' + layer,
                    [x, 3.45 + layer * .78 + .18 * (i % 3), z], [span, 1.35, span],
                    [.028, .22 + .07 * layer, .19], false, [0, .57 * i, 0]));
            }
        }
        for (let i = 0; i < 9; i++)
            objects.push(block('path-' + side + '-' + i, [.75 * side, .01, 3.5 - i], [.08, .02, .48], gold));
    }
    const scene = chamber('woodland', moss, [.05, .21, .2], objects);
    const rig = {mode: 'first_person', settings: scene.camera.first_person};
    delete scene.camera;
    const eyes = object('eyes', [0, 0, 0], [1, 1, 1], [component('camera', {settings: {lens, rig}})]);
    const handle = object('grip', [.27, -.19, -.54], [1, 1, 1], []);
    scene.entities.push({...eyes, parent: 'walker'}, {...handle, parent: 'eyes'});
    for (const [key, y, w, h, color] of [
        ['lantern-base', -.075, .105, .022, brass], ['lantern-glass', 0, .076, .13, gold],
        ['lantern-cap', .075, .105, .022, brass], ['lantern-finial', .1, .038, .03, cyan],
    ]) {
        scene.entities.push({...block(key, [0, y, 0], [w, h, w], color), parent: 'grip'});
    }
    scene.default_game_camera = 'eyes';
    scene.bindings.first_person_held = 'grip';
    return scene;
}

function workshop() {
    const objects = [
        block('lens', [0, 1.65, -3], [5, 1.25, .4], cyan, true),
        block('focus-mark', [0, -2, -3], [.22, .22, .22], brass, false, [.55, .2, .73]),
        block('shield', [0, 1.5, .6], [1.7, 3, .54], ink, true),
        block('workbench', [0, .42, -3], [5.6, .84, 1], brass, true),
    ];
    for (const side of [-1, 1]) {
        objects.push(block('post-' + side, [side * 2.6, 1.6, -3], [.15, 2, .52], gold));
        for (let i = 0; i < 5; i++)
            objects.push(block('vent-' + side + '-' + i, [side * .52, .62 + i * .44, .89],
                [.43, .07, .05], brass, false, [0, 0, side * .38]));
    }
    return chamber('workshop', steel, ink, objects);
}

function observatory() {
    const objects = [
        object('vista', [0, 2.4, 4], [1, 1, 1], [component('camera', {settings: {lens, rig: {mode: 'fixed'}}})]),
        block('disc', [0, 2.4, -2], [1, 1, 1], steel, false, [.55, .2, .73]),
        block('horizon', [0, 3, -6], [25, 14, .5], ink),
    ];
    for (let i = 0; i < 24; i++) {
        const angle = Math.PI * i / 12;
        const major = i % 3 === 0;
        objects.push(block('dial-' + i, [2.35 * Math.cos(angle), 2.4 + 2.35 * Math.sin(angle), -2.3],
            [major ? .52 : .22, .07, .12], major ? gold : steel, false, [0, 0, angle]));
    }
    for (let i = 0; i < 3; i++)
        objects.push(block('star-' + i, [0, 2.4, -2], [.24, .24, .24], cyan, false, [.5, .1, .7]));
    return chamber('observatory', ink, ink, objects);
}

export function generate(destination) {
    const root = resolve(destination);
    mkdirSync(root); // Never overwrite an existing project.
    const assets = join(root, 'assets');
    for (const sub of ['models', 'scenes', 'ui']) mkdirSync(join(assets, sub), {recursive: true});
    function asset(id, path, kind, bytes) {
        writeFileSync(join(assets, path), bytes);
        return {id, path, kind, revision: 1, bytes: bytes.length,
            fingerprint: createHash('sha256').update(bytes).digest('hex')};
    }
    const {ids: {pause, ...pages}, records} = screens(asset);
    const cube = readFileSync(resolve(import.meta.dirname, '../../../apps/editor-host/src-tauri/assets/primitives/cube.glb'));
    writeFileSync(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: [
        {...asset(cubeId, 'models/cube.glb', 'model', cube), meshes: [{index: 0, name: 'Cube', primitives: 1}]},
        asset(sparkId, 'spark.wav', 'audio_clip', sparkClip()), ...records
    ]}, null, 2));
    cpSync(join(import.meta.dirname, 'gameplay'), join(assets, 'gameplay'), {recursive: true});
    const scenes = Object.entries({woodland, workshop, observatory}).map(([id, build]) => {
        const asset_path = 'scenes/' + id + '.json';
        writeFileSync(join(assets, asset_path), JSON.stringify(build(), null, 2));
        return {id, asset_path};
    });
    const actions = {jump: 'space', duck: 'c', retry: 'r', menu: 'm', inventory: 'i', book: 'b', compass: 'v', next: 'f', use: 'e', back: 'q'};
    const manifest = {
        schema_version: 1, name, fixed_hz: 60, max_catchup_steps: 8,
        game_pause_ui: pause, gameplay_module: 'project', gameplay_settings: {
            screens: pages,
            actions: Object.keys(actions),
            entrances: [{scene: 'workshop', name: 'south', actor: 'walker', marker: 'workshop-door'}],
            objects: ['walker', 'workshop-door', 'floor', 'fallen-trunk', 'pickup', 'arch', 'ember', 'shield', 'lens', 'focus-mark',
                'west-ward', 'east-ward', 'west-field', 'east-field', 'disc', 'vista', 'star-0', 'star-1', 'star-2'],
            targeting: {center: true, distance: 15, mask: 1, exclude: 'walker'},
            events: ['gather', 'focus', 'kindle', 'chime', 'strike'], runtime: ['west', 'east', 'impact', 'phase', 'darkness', 'page', 'sector'],
            variables: {bag: {kind: 'items', persistent: true}, focus_point: {kind: 'position', persistent: true}},
            effects: [
                {event: 'strike', tick: 0, action: {kind: 'burst', color: gold, count: 8}},
                {event: 'strike', tick: 0, motion: 'full', action: {kind: 'lens', degrees: 3, duration_ticks: 9}},
                {event: 'strike', tick: 0, motion: 'reduced', action: {kind: 'burst', color: cyan, count: 4}},
                {event: 'focus', tick: 1, action: {kind: 'audio', binding: 'chime'}},
                {event: 'focus', tick: 0, action: {kind: 'feedback', binding: 'impact', value: 1}},
                {event: 'focus', tick: 60, action: {kind: 'feedback', binding: 'impact', value: 0}},
                {event: 'focus', tick: 0, action: {kind: 'lens', degrees: -4, duration_ticks: 18}},
                {event: 'gather', tick: 0, action: {kind: 'burst', color: gold, count: 18}},
                {event: 'focus', tick: 0, action: {kind: 'burst', color: cyan, count: 24}},
                {event: 'kindle', tick: 0, action: {kind: 'material', entity: 'disc',
                    parameter: 'reflection', value: .65, duration_ticks: 60}},
                {event: 'kindle', tick: 0, action: {kind: 'burst', color: cyan, count: 12}},
                {event: 'kindle', tick: 88, action: {kind: 'burst', color: gold, count: 52}},
            ],
            save_id: 'lantern_meridian', save_version: 1,
        },
        startup_scene_id: 'woodland', scenes, behaviors: [],
        input_profile: {schema_version: 1,
            movement: {negative_x: 'a', positive_x: 'd', negative_y: 's', positive_y: 'w'},
            actions: Object.entries(actions).map(([id, key]) => ({id, key}))
        }
    };
    const path = join(root, 'project.json');
    writeFileSync(path, JSON.stringify(manifest, null, 2));
    return path;
}

if (import.meta.main) {
    if (!process.argv[2]) throw new Error('Pass a new project directory.');
    console.log(generate(process.argv[2]));
}
