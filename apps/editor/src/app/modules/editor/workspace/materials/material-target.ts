import type {ComponentRecord} from '../../../../core/editor/editor-components';
import type {SceneEntity} from '../../../../core/editor/editor.models';

export interface MaterialTarget extends Partial<Pick<SceneEntity,
    'model_path' | 'animation' | 'animator' | 'terrain_tile' | 'water_surface' | 'component_views'>> {
    readonly components?: readonly ComponentRecord[];
}

/** The native static-mesh contract includes hidden meshes and excludes disabled animation attachments too. */
export function acceptsSaturation(target: MaterialTarget | undefined, components: readonly ComponentRecord[] = []): boolean {
    if (target?.animation || target?.animator || target?.terrain_tile || target?.water_surface) return false;
    const records = target?.component_views ?? target?.components ?? components;
    return !records.some(({data}) => data.kind === 'animation' || data.kind === 'animator' ||
        data.kind === 'terrain_tile' || data.kind === 'water_surface');
}

export function isMaterialTarget(target: MaterialTarget): boolean {
    const records = target.component_views ?? target.components;
    const hasMesh = records ? records.some(({data}) => data.kind === 'mesh_renderer')
        : !!target.model_path && target.model_path !== '__no_mesh__';
    return hasMesh && acceptsSaturation(target);
}
