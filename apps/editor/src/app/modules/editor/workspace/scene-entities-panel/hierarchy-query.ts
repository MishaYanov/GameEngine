import {type HierarchyEntity, matchesHierarchyType} from './scene-entities.model';

interface Restrictions {
    hidden: ReadonlySet<string>;
    locked: ReadonlySet<string>;
}

function hasType(entity: HierarchyEntity, type: string, restrictions: Restrictions): boolean {
    switch (type) {
        case 'hidden': return restrictions.hidden.has(entity.key);
        case 'locked': return restrictions.locked.has(entity.key);
        default: return matchesHierarchyType(entity, type);
    }
}

function propertyMatches(entity: HierarchyEntity, key: string, value: string, restrictions: Restrictions): boolean {
    switch (key) {
        case 'asset':
            return [entity.model_path, entity.asset_id, entity.mesh_id].some(id => id?.toLocaleLowerCase().includes(value));
        case 'material': {
            const material = entity.material;
            switch (value) {
                case 'default': return !!entity.renderable && !material;
                case 'override': return !!material;
                case 'graph': return !!material?.source_graph;
                case 'pbr': return !!material?.pbr;
                default: return !!material?.pbr?.weathering?.mask_asset_id.toLocaleLowerCase().includes(value);
            }
        }
        case 'missing': return value === 'collider' && hasType(entity, 'missingCollider', restrictions);
        case 'component':
            return hasType(entity, value, restrictions) ||
                !!entity.component_views?.some(record => record.data.kind.toLocaleLowerCase().includes(value));
        case 'is': return hasType(entity, value, restrictions);
        default: return false;
    }
}

/** Preserve folder/name search while allowing multiple field constraints in any saved query. */
export function hierarchyQuery(query: string, type: string, restrictions: Restrictions) {
    const fields: [string, string][] = [];
    const text = query.replace(/(?:^|\s)(asset|material|missing|component|is):(?:"([^"]+)"|(\S+))/gi,
        (_, key: string, phrase: string | undefined, token: string) => {
            fields.push([key.toLowerCase(), (phrase ?? token).toLocaleLowerCase()]);
            return ' ';
        }).trim();
    const include = type || fields.length ? (entity: HierarchyEntity) =>
        (!type || hasType(entity, type, restrictions)) &&
        fields.every(([key, value]) => propertyMatches(entity, key, value, restrictions)) : undefined;
    return {text, include};
}
