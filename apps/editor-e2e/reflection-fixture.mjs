import {mkdir, readFile, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {hash, readProbe} from './material-fixture.mjs';

export async function bindDefinitions(root, data, definitions) {
    const assets = join(root, 'assets');
    await mkdir(join(assets, 'materials'));
    const records = [];
    for (const [key, definition] of Object.entries(definitions)) {
        const id = '30000000-0000-4000-8000-00000000000' + (records.length + 1);
        const path = 'materials/' + key + '.material.json';
        const bytes = Buffer.from(JSON.stringify({schema_version: 1, parameters: {}, ...definition}));
        await writeFile(join(assets, path), bytes);
        records.push({id, path, kind: 'material', revision: 1, fingerprint: hash(bytes), bytes: bytes.length});
        const owner = data.entities.find(entity => entity.key === key);
        const material = owner.components[0].data.material;
        delete material.saturation;
        material.binding = {asset_id: id};
    }
    await writeFile(join(assets, 'asset-catalog.json'), JSON.stringify({schema_version: 1, assets: records}));
    await writeFile(join(assets, 'scenes/materials.json'), JSON.stringify(data));
}

async function setup(root) {
    const data = JSON.parse(await readFile(join(root, 'assets/scenes/materials.json'), 'utf8'));
    const find = key => data.entities.find(entity => entity.key === key);
    data.environment.ambient_linear = [.035, .035, .035];
    data.environment.lighting = {exposure: {mode: 'manual', compensation_ev: 0}};
    const target = find('target');
    target.transform.scale[1] = .85;
    target.transform.position[1] = 3.775;
    target.components.push({id: 'shape', enabled: true, schema_version: 1, data: {
        kind: 'collider', collider: {kind: 'box', half_extents: [.5, .5, .01], offset: [0, 0, 0], interaction: {sensor: false}},
    }});
    const mirror = structuredClone(find('half'));
    mirror.name = mirror.key = 'mirror';
    mirror.transform = {position: [0, 1.4, 5], rotation: [-Math.PI / 2, 0, 0], scale: [12, 10, 1]};
    data.entities.push(mirror, {
        key: 'lamp', name: 'Lamp', active: true,
        transform: {position: [-1.6, 4.5, 3], rotation: [0, 0, 0], scale: [1, 1, 1]},
        components: [{id: 'lamp', schema_version: 1, enabled: false, data: {kind: 'light',
            settings: {kind: 'point', color: [1, 0, 0], intensity: 0, range: 6}}}],
    });
    find('zone').components[1].data.behavior.definition.states[0].on_enter.push(
        {kind: 'set_surface_height', entity: 'target', height: 1.7},
        {kind: 'set_light', entity: 'lamp', enabled: true, intensity: 6, color: [0, 1, 0]});
    await bindDefinitions(root, data, {
        target: {parameters: {reflection: {type: 'float', value: .1}}},
        control: {parameters: {reflection_probe: {type: 'vector4', value: [7, 5, 5, .8]}}},
        mirror: {parameters: {planar_reflection: {type: 'float', value: 1}}},
    });
}

function sample(frame) {
    return [[-1.6, 4.6, 1], [-1.6, 3.75, 1], [-1.6, -.95, 1]].map(p => readProbe(frame, p, 2).mean);
}

export const reflections = {
    name: 'Reflections, live lights and surface height survive independent export', setup, sample,
    matches(frame) {
        if (frame.width < 320 || frame.height < 240) return false;
        const [raised, lower, mirror] = sample(frame);
        return [raised, lower, mirror].every(([r, g, b]) => g > Math.max(r, b) + 50);
    },
};
