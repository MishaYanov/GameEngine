import type {ComponentRecord} from '../../../../core/editor/editor-components';

// Match field names even while the editing form is closed. Skip arrays such as
// particle surface vertices and terrain samples, which can contain millions of numbers.
export function matchesComponentProperty(component: ComponentRecord, label: string, query: string): boolean {
    const terms = [label, component.data.kind, component.enabled ? 'enabled' : 'disabled'];
    if (component.data.kind === 'mesh_renderer') terms.push('material saturation');
    if (component.data.kind === 'animation' || component.data.kind === 'particle_emitter') terms.push('environment time');
    function collect(value: unknown, depth: number): void {
        if (depth > 6 || !value || typeof value !== 'object' || Array.isArray(value)) return;
        for (const [key, child] of Object.entries(value)) {
            terms.push(key);
            if (typeof child === 'string') terms.push(child);
            else collect(child, depth + 1);
        }
    }
    collect(component.data, 0);
    const haystack = terms.join(' ').replaceAll('_', ' ').toLowerCase();
    return query.trim().toLowerCase().split(/\s+/).every(word => haystack.includes(word));
}
