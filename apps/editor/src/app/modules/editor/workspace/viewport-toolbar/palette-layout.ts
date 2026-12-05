import {isConfigObject} from '../../../../shared/models/config.model';

export const groups = [
    {id: 'transform', label: 'Transform'},
    {id: 'snap', label: 'Snapping'},
    {id: 'view', label: 'View'},
    {id: 'cube', label: 'Orientation cube'},
] as const;
export type Group = typeof groups[number]['id'];
export interface Point {x: number; y: number}
export interface Size {width: number; height: number}
export type Frame = Point & Size;
export type Placement = {mode: 'float' | 'dock' | 'hide'; position?: Point};
export type Layout = Partial<Record<Group, Placement>>;

export function readLayout(value: unknown): Layout {
    const layout: Layout = {};
    if (!isConfigObject(value)) return layout;
    for (const {id} of groups) {
        const item = value[id];
        if (!isConfigObject(item)) continue;
        const mode = item['mode'];
        if (mode !== 'float' && mode !== 'dock' && (mode !== 'hide' || id === 'view')) continue;
        const p = item['position'];
        const x = isConfigObject(p) ? p['x'] : null;
        const y = isConfigObject(p) ? p['y'] : null;
        layout[id] = typeof x === 'number' && Number.isFinite(x) && typeof y === 'number' && Number.isFinite(y)
            ? {mode, position: {x, y}} : {mode};
    }
    return layout;
}

const gap = 6;
const inset = 9;

// Fit the preferred point or the closest free spot beside another group. Placement is
// derived from saved preferences so shrinking a pane never overwrites its full-size layout.
export function arrange(area: Size, sizes: Partial<Record<Group, Size>>, layout: Layout, moving?: Group) {
    const placed: Frame[] = [];
    const result: Partial<Record<Group, Point>> = {};
    const order: Group[] = ['cube', 'transform', 'snap', 'view'];
    // Existing manual placements stay put while dragging a different group.
    const priority = (id: Group) => id === moving ? 1 : layout[id]?.position ? 2 : 0;
    for (const id of order.sort((a, b) => priority(b) - priority(a))) {
        const size = sizes[id];
        if (!size || (layout[id]?.mode ?? 'float') !== 'float') continue;
        const {width, height} = size;
        const maxX = area.width - width - inset;
        const maxY = area.height - height - inset;
        if (maxX < inset || maxY < inset) continue;
        const wanted = layout[id]?.position ?? {x: id === 'cube' ? maxX : inset, y: inset};
        const x = Math.max(inset, Math.min(maxX, wanted.x));
        const y = Math.max(inset, Math.min(maxY, wanted.y));
        const xs = [x, inset, maxX, ...placed.flatMap(p => [p.x + p.width + gap, p.x - width - gap])];
        const ys = [y, inset, maxY, ...placed.flatMap(p => [p.y + p.height + gap, p.y - height - gap])];
        let score = Infinity;
        for (const left of xs) for (const top of ys) {
            if (left < inset || top < inset || left > maxX || top > maxY) continue;
            if (placed.some(p => left < p.x + p.width + gap && left + width + gap > p.x &&
                top < p.y + p.height + gap && top + height + gap > p.y)) continue;
            const distance = layout[id]?.position ? Math.hypot(left - x, top - y) : top * area.width + Math.abs(left - x);
            if (distance < score) {
                score = distance;
                result[id] = {x: left, y: top};
            }
        }
        const position = result[id];
        if (position) placed.push({...size, ...position});
    }
    return result;
}
