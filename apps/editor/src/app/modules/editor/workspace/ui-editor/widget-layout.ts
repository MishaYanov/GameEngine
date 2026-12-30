import {type UiDocument, type UiWidget, validGameplayKey} from '../../../../core/editor/ui-document.models';
import {parseF32} from '../../../../core/editor/authoring-number';

export interface LayoutDraft {
    mode: string;
    count: string;
    distance: string;
    pattern: string;
}

export function freeId(stem: string, used: Set<string>): string {
    const base = stem.slice(0, 24);
    let candidate = base;
    for (let suffix = 2; used.has(candidate); suffix++) candidate = base + '-' + suffix;
    used.add(candidate);
    return candidate;
}

export function subtree(id: string, widgets: readonly UiWidget[]): Set<string> {
    const result = new Set([id]);
    for (const parent of result) {
        for (const widget of widgets) {
            if (widget.parent === parent) result.add(widget.id);
        }
    }
    return result;
}

function offset(widget: UiWidget, mode: string, distance: number, index: number, count: number): UiWidget['offset'] {
    const [x, y] = widget.offset;
    if (mode === 'horizontal') return [x + index * distance, y];
    if (mode === 'vertical') return [x, y + index * distance];
    const angle = index * 2 * Math.PI / count;
    // Keep the cardinal points exact even at the coordinate limit.
    const unit = (value: number) => Math.abs(value) < 1e-12 ? 0 : value;
    return [x + distance * unit(Math.sin(angle)), y - distance * unit(Math.cos(angle))];
}

export function repeatLayout(doc: UiDocument, root: UiWidget, draft: LayoutDraft): UiDocument | string {
    if (!doc.widgets.includes(root)) return 'Select a widget to repeat.';
    const {mode, pattern} = draft;
    if (!['horizontal', 'vertical', 'radial'].includes(mode)) return 'Choose a layout.';
    const count = Number(draft.count);
    const distance = parseF32(draft.distance);
    if (!/^\d+$/.test(draft.count) || count < 2 || count > 256) return 'Choose 2 to 256 items including the selection.';
    if (distance === null || distance <= 0 || distance > 16384) return 'Enter a distance above 0 and up to 16384.';
    if (pattern && !pattern.includes('{i}')) return 'Include {i} for the item number or leave the pattern blank.';
    const tree = subtree(root.id, doc.widgets);
    if (doc.widgets.length + tree.size * (count - 1) > 256) return 'This layout would exceed 256 widgets including children.';
    const template = doc.widgets.filter(item => tree.has(item.id));
    const used = new Set(doc.widgets.map(item => item.id));
    const widgets = [...doc.widgets];
    const bindings = template.filter(item => item.binding?.source === 'gameplay');
    if (!bindings.length) bindings.push(root);
    if (pattern && bindings.length > 1 && !pattern.includes('{key}')) return 'Include {key} to preserve distinct gameplay keys in this panel.';
    for (let i = 0; i < count; i++) {
        const position = offset(root, mode, distance, i, count);
        if (position.some(value => Math.abs(value) > 16384)) return 'Layout offsets must stay between −16384 and 16384.';
        const ids = new Map(template.map(item => [item.id, i === 0 ? item.id : freeId(item.id, used)]));
        for (const item of template) {
            let binding = item.binding;
            if (pattern && bindings.includes(item)) {
                const target = pattern.replaceAll('{i}', String(i + 1)).replaceAll('{key}', binding?.target ?? '');
                if (!validGameplayKey(target)) return 'Generated keys need 1 to 64 letters A–Z, digits, dots, underscores or hyphens.';
                binding = {source: 'gameplay', field: 'value', target};
            }
            const label = item.label + ' ' + (i + 1);
            const widget: UiWidget = {
                ...item, id: ids.get(item.id)!, binding,
                label: i && item === root && new TextEncoder().encode(label).length <= 80 ? label : item.label,
                parent: item.parent ? ids.get(item.parent) ?? item.parent : undefined,
                offset: item === root ? position : item.offset,
            };
            if (i === 0) widgets[doc.widgets.indexOf(item)] = widget;
            else widgets.push(widget);
        }
    }
    const document = {...doc, widgets};
    if (new TextEncoder().encode(JSON.stringify(document, null, 2)).length > 256 * 1024) {
        return 'This layout would exceed the 256 KiB document limit.';
    }
    return document;
}
