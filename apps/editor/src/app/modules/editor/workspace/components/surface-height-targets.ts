import {isMaterialTarget} from '../materials/material-target';
import type {ComponentTarget} from './component-draft';

/** A resized root also moves its descendants. Exclude roots with dependent physics. */
export function surfaceHeightTargets(targets: readonly ComponentTarget[]): readonly ComponentTarget[] {
    const parents = new Map(targets.map(target => [target.key, target.parent]));
    const blocked = new Set<string>();
    const eligible: ComponentTarget[] = [];
    for (const target of targets) {
        const records = target.component_views ?? target.components ?? [];
        const attachment = records.find(component => component.data.kind === 'collider');
        const collider = attachment?.data.kind === 'collider' ? attachment.data.collider : target.collider;
        const controller = target.character_controller || target.player_controller ||
            records.some(({data}) => data.kind === 'character_controller' || data.kind === 'player_controller');
        if (target.parent != null) {
            if (collider || controller || target.terrain_tile || target.water_surface ||
                records.some(({data}) => data.kind === 'terrain_tile' || data.kind === 'water_surface')) {
                let ancestor: string | null | undefined = target.parent;
                while (ancestor != null && !blocked.has(ancestor)) {
                    blocked.add(ancestor);
                    ancestor = parents.get(ancestor);
                }
            }
            continue;
        }
        const transform = target.transform;
        if (!transform || target.active === false || target.boundRigidBody || controller ||
            target.collision_enabled === false || attachment?.enabled === false ||
            collider?.kind !== 'box' || collider.interaction?.sensor || !isMaterialTarget(target) ||
            !transform.rotation.every(value => value === 0) ||
            !transform.scale.every(value => Number.isFinite(value) && value > 0)) continue;
        eligible.push(target);
    }
    return eligible.filter(target => !blocked.has(target.key));
}
