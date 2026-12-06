import {describe, expect, it} from 'vitest';
import {allowsFolder, availableObjectMenuActions, objectMenuEntry} from './editor-object-menu';

describe('Object catalog availability', () => {
    const primitives = ['create_plane', 'create_cube', 'create_sphere', 'create_capsule'] as const;

    it('shows every built-in shape together once the native host supports the catalog', () => {
        const unavailable = availableObjectMenuActions(new Set(['create_empty']), false);
        const available = availableObjectMenuActions(new Set(['create_empty']), true);
        expect(available.filter(id => !unavailable.includes(id))).toEqual(primitives);
        for (const id of primitives) {
            const entry = objectMenuEntry(id)!;
            expect(entry.action.kind).toBe('primitive');
            expect(allowsFolder(entry)).toBe(true);
        }
        expect(allowsFolder(objectMenuEntry('create_point_light')!)).toBe(true);
    });

    it('offers direct Spot Light creation when the native lighting contract is available', () => {
        expect(availableObjectMenuActions(new Set(['create_light']), false)).not.toContain('create_spot_light');
        expect(availableObjectMenuActions(new Set(['set_scene_lighting']), false)).not.toContain('create_spot_light');
        expect(availableObjectMenuActions(new Set(['create_light', 'set_scene_lighting']), false)).toContain('create_spot_light');
        expect(objectMenuEntry('create_spot_light')?.action).toMatchObject({kind: 'create', command: {
            type: 'create_light', light_kind: 'spot',
        }});
    });
});
