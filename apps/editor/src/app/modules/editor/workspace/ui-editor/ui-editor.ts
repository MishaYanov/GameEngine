import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, effect, inject, signal, untracked} from '@angular/core';
import {ContextActionBuilder} from '../../../../shared/actions/context-action';
import {ContextMenuBuilder, type ContextMenuItem} from '../../../../shared/builder/context-menu-builder';
import {EditorContextMenuTrigger} from '../../../../shared/components/context-menu/context-menu-trigger';
import {UiEditorService} from './ui-editor.service';
import {RepeatWidget} from './repeat-widget';
import {UI_WIDGET_KINDS, validGameplayKey, type UiBindingField, type UiBindingSource, type UiWidget, type UiWidgetPreview} from '../../../../core/editor/ui-document.models';
import {EditorSearchPicker, type SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import type {Vec2, Vec4} from '../../../../core/editor/editor.models';

type LayoutField = 'anchor' | 'anchor_max' | 'pivot' | 'offset' | 'size';

interface Drag {
    readonly widget: UiWidget;
    readonly document: NonNullable<ReturnType<UiEditorService['document']>>;
    readonly pointer: number;
    readonly origin: Vec2;
    readonly target: HTMLElement;
    readonly unitsPerPixel: Vec2;
}

const POSITION_PRESETS: readonly {label: string; point: Vec2}[] = [
    {label: 'Center', point: [0.5, 0.5]},
    {label: 'Top', point: [0.5, 0]},
    {label: 'Bottom', point: [0.5, 1]},
    {label: 'Left', point: [0, 0.5]},
    {label: 'Right', point: [1, 0.5]},
];

const PREVIEW_EXTENTS = [
    {name: 'Widescreen 16:9', width: 960, height: 540},
    {name: 'Standard 4:3', width: 720, height: 540},
    {name: 'Ultrawide 21:9', width: 1260, height: 540},
] as const;

const LAYOUT_FIELDS: readonly {key: LayoutField; name: string; min: number; max: number; step: number}[] = [
    {key: 'anchor', name: 'Anchor', min: 0, max: 1, step: 0.05},
    {key: 'anchor_max', name: 'Stretch anchor', min: 0, max: 1, step: 0.05},
    {key: 'pivot', name: 'Pivot', min: 0, max: 1, step: 0.05},
    {key: 'offset', name: 'Offset', min: -16384, max: 16384, step: 1},
    {key: 'size', name: 'Size', min: 0, max: 16384, step: 1},
];

@Component({
    selector: 'editor-ui-workspace',
    imports: [DecimalInput, EditorContextMenuTrigger, EditorSearchPicker, RepeatWidget],
    templateUrl: './ui-editor.html',
    styleUrl: './ui-editor.scss',
    host: {'(keydown)': 'workspaceKey($event)'},
})
export class UiEditor {
    protected readonly workspace = inject(UiEditorService);
    protected readonly kinds = UI_WIDGET_KINDS;
    protected readonly extents = PREVIEW_EXTENTS;
    protected readonly fields = LAYOUT_FIELDS;
    protected readonly positions = POSITION_PRESETS;
    protected readonly axes = [0, 1] as const;
    protected readonly previewSize = signal(0);
    protected readonly previewHealth = signal(75);
    protected readonly previewGrounded = signal(true);
    protected readonly previewSpeed = signal(4);
    protected readonly previewBounds = signal<ReadonlyMap<string, UiWidgetPreview>>(new Map());
    protected readonly imageSources = signal<ReadonlyMap<string, string>>(new Map());
    protected readonly imageError = signal<string | null>(null);
    private readonly imageIds = computed(() => [...new Set(this.workspace.document()?.widgets.flatMap(widget => widget.image ? [widget.image] : []))].sort().join(','));
    protected readonly previewError = signal<string | null>(null);
    private readonly dragState = signal<Drag | null>(null);
    private readonly delta = signal<Vec2>([0, 0]);
    protected readonly dragging = computed(() => this.activeDrag() !== null);
    private readonly activeDrag = computed(() => {
        const drag = this.dragState();
        return drag?.document === this.workspace.document() && !this.workspace.pending() ? drag : null;
    });
    protected readonly liveOffset = computed<Vec2>(() => {
        const widget = this.workspace.selected();
        if (!widget) return [0, 0];
        return this.activeDrag()?.widget.id === widget.id ? this.shiftedOffset(widget) : widget.offset;
    });
    protected readonly extent = computed(() => PREVIEW_EXTENTS[this.previewSize()] ?? PREVIEW_EXTENTS[0]);
    protected readonly textures = computed(() => this.workspace.assetFiles().flatMap(asset =>
        asset.kind === 'texture' && asset.asset_id && asset.path.toLowerCase().endsWith('.png')
            ? [{id: asset.asset_id, label: asset.name, description: asset.path}] : []));
    protected readonly scripts = computed(() => this.workspace.assetFiles().flatMap(asset =>
        asset.kind === 'rust_script' && asset.asset_id
            ? [{id: asset.asset_id, label: asset.name, description: asset.path}] : []));
    private readonly scene = computed(() => this.workspace.snapshot()?.document);
    private readonly objects = computed<readonly SearchPickerOption[]>(() => (this.scene()?.entities ?? [])
        .map(entity => ({id: entity.key, label: entity.name, description: entity.key})));
    private readonly roles = computed<readonly SearchPickerOption[]>(() => Object.entries(this.scene()?.bindings ?? {})
        .map(([id, target]) => ({id, label: id, description: target})));
    private readonly widgets = computed(() => new Map(this.workspace.document()?.widgets.map(widget => [widget.id, widget])));
    protected readonly drawOrder = computed(() => [...this.previewBounds().keys()].flatMap(id => {
        const widget = this.widgets().get(id);
        return widget ? [widget] : [];
    }));
    private readonly displayBounds = computed(() => {
        const source = this.previewBounds();
        const drag = this.activeDrag();
        if (!drag) return source;

        const [dx, dy] = this.delta();
        const scale = this.layoutScale(drag.document);
        const {width, height} = this.extent();
        const moved = new Set([drag.widget.id]);
        const result = new Map<string, UiWidgetPreview>();
        for (const [id, item] of source) {
            const parent = this.widgets().get(id)?.parent;
            const affected = moved.has(id) || (parent !== undefined && moved.has(parent));
            if (!affected) {
                result.set(id, item);
                continue;
            }
            moved.add(id);
            const [x, y, w, h] = item.rect;
            const px = x + dx * scale;
            const py = y + dy * scale;
            const [cx, cy, cw, ch] = (parent ? result.get(parent)?.clip : undefined) ?? [0, 0, width, height];
            const left = Math.max(cx, px);
            const top = Math.max(cy, py);
            result.set(id, {
                id, rect: [px, py, w, h], clip: [
                    left, top, Math.max(0, Math.min(cx + cw, px + w) - left),
                    Math.max(0, Math.min(cy + ch, py + h) - top),
                ],
            });
        }
        return result;
    });
    private readonly contextActions = ContextMenuBuilder.create<UiWidget>()
        .action(ContextActionBuilder.create<UiWidget>('widget.forward', 'Bring Forward')
            .enabledWhen(widget => this.currentWidget(widget) && this.workspace.canMove(widget, 1))
            .run(widget => this.workspace.move(widget, 1)).build())
        .action(ContextActionBuilder.create<UiWidget>('widget.backward', 'Send Backward')
            .enabledWhen(widget => this.currentWidget(widget) && this.workspace.canMove(widget, -1))
            .run(widget => this.workspace.move(widget, -1)).build())
        .action(ContextActionBuilder.create<UiWidget>('widget.duplicate', 'Duplicate')
            .enabledWhen(widget => this.currentWidget(widget) && this.workspace.canAdd())
            .run(widget => this.workspace.duplicate(widget)).build())
        .separator()
        .action(ContextActionBuilder.create<UiWidget>('widget.delete', 'Delete')
            .icon('trash').destructive()
            .enabledWhen(widget => this.currentWidget(widget))
            .run(widget => this.workspace.delete(widget)).build());
    private readonly layoutVersion = computed(() => {
        const doc = this.workspace.document();
        return doc ? JSON.stringify([doc.reference_size, doc.widgets.map(widget =>
            [widget.id, widget.parent, widget.anchor, widget.anchor_max, widget.pivot, widget.offset, widget.size, widget.visible])]) : '';
    });

    constructor() {
        void this.workspace.refresh();
        effect(() => {
            if (this.dragState() && !this.activeDrag()) this.cancelDrag();
        });
        effect(onCleanup => {
            const version = this.layoutVersion();
            const document = version ? untracked(this.workspace.document) : null;
            const {width, height} = this.extent();
            let current = true;
            this.previewError.set(null);
            if (!document) {
                this.previewBounds.set(new Map());
                return;
            }
            const timer = setTimeout(() => {
                void this.workspace.preview(document, width, height).then(items => {
                    if (current) this.previewBounds.set(new Map(items.map(item => [item.id, item])));
                }, (error: unknown) => {
                    if (current) {
                        this.previewError.set(error instanceof Error ? error.message : 'Preview unavailable.');
                        this.previewBounds.set(new Map());
                    }
                });
            }, 40);
            onCleanup(() => {
                current = false;
                clearTimeout(timer);
            });
        });
        effect(onCleanup => {
            const ids = this.imageIds().split(',').filter(Boolean);
            let current = true;
            const sources = new Map<string, string>();
            this.imageSources.set(sources);
            this.imageError.set(null);
            for (const id of ids) {
                void this.workspace.readTexture(id).then(blob => {
                    if (!current) return;
                    sources.set(id, URL.createObjectURL(blob));
                    this.imageSources.set(new Map(sources));
                }, () => {
                    if (current) this.imageError.set('One or more widget textures could not be previewed.');
                });
            }
            onCleanup(() => {
                current = false;
                for (const url of sources.values()) URL.revokeObjectURL(url);
            });
        });
    }

    protected workspaceKey(event: KeyboardEvent): void {
        if (!(event.ctrlKey || event.metaKey) || event.altKey || event.repeat) return;
        if (event.key.toLowerCase() === 's') {
            event.preventDefault();
            event.stopPropagation();
            if (this.workspace.canSave()) void this.workspace.save();
            return;
        }
        if (event.target instanceof HTMLElement && event.target.matches('input,textarea,select,[contenteditable="true"]')) return;
        if (event.key.toLowerCase() !== 'z' && event.key.toLowerCase() !== 'y') return;
        event.preventDefault();
        event.stopPropagation();
        if (event.key.toLowerCase() === 'y' || event.shiftKey) this.workspace.redo();
        else this.workspace.undo();
    }

    protected open(id: string): void {
        if (id) void this.workspace.open(id);
    }

    protected bounds(widget: UiWidget): Vec4 | null {
        const item = this.displayBounds().get(widget.id);
        if (!item) return null;
        const {width, height} = this.extent();
        const [x, y, w, h] = item.rect;
        return [x / width * 100, y / height * 100, w / width * 100, h / height * 100];
    }

    protected clipping(widget: UiWidget): string | null {
        const item = this.displayBounds().get(widget.id);
        if (!item) return null;
        const [x, y, width, height] = item.rect;
        const [cx, cy, clipWidth, clipHeight] = item.clip;
        if (clipWidth <= 0 || clipHeight <= 0) return 'inset(50%)';
        if (width <= 0 || height <= 0) return null;
        const inset = [
            (cy - y) / height, (x + width - cx - clipWidth) / width,
            (y + height - cy - clipHeight) / height, (cx - x) / width,
        ];
        return inset.some(value => value > 0.0001)
            ? 'inset(' + inset.map(value => Math.max(0, value) * 100 + '%').join(' ') + ')' : null;
    }

    protected tint(widget: UiWidget): string {
        const [r, g, b, a] = widget.color;
        return `rgba(${r * 255}, ${g * 255}, ${b * 255}, ${a})`;
    }

    protected colorInput(widget: UiWidget): string {
        return '#' + widget.color.slice(0, 3).map(c => Math.round(c * 255).toString(16).padStart(2, '0')).join('');
    }

    protected changeTint(widget: UiWidget, hex: string): void {
        const rgb = [1, 3, 5].map(index => Number.parseInt(hex.slice(index, index + 2), 16) / 255);
        if (rgb.every(Number.isFinite)) {
            this.workspace.updateWidget(widget.id, {color: [rgb[0], rgb[1], rgb[2], widget.color[3]]});
        }
    }

    protected changeOpacity(widget: UiWidget, value: number): void {
        if (Number.isFinite(value) && value >= 0 && value <= 1) {
            const [r, g, b] = widget.color;
            this.workspace.updateWidget(widget.id, {color: [r, g, b, value]});
        }
    }

    protected widgetMenu(widget: UiWidget): () => readonly ContextMenuItem[] {
        return () => this.contextActions.build(widget);
    }

    protected placeWidget(widget: UiWidget, point: Vec2): void {
        const document = this.workspace.document();
        if (!document) return;
        const bounds = this.previewBounds().get(widget.id)?.rect;
        const scale = this.layoutScale(document);
        const maxSize = 16_384;
        const size: Vec2 = widget.anchor_max && bounds
            ? [Math.min(maxSize, bounds[2] / scale), Math.min(maxSize, bounds[3] / scale)] : widget.size;
        this.workspace.updateWidget(widget.id, {anchor: point, anchor_max: undefined, pivot: point, offset: [0, 0], size});
    }

    private currentWidget(widget: UiWidget): boolean {
        return this.widgets().get(widget.id) === widget && this.workspace.available() && !this.workspace.pending() &&
            !this.dragging();
    }

    protected changeLayout(widget: UiWidget, key: LayoutField, axis: 0 | 1, value: number): void {
        const field = this.fields.find(item => item.key === key);
        if (!field || !Number.isFinite(value) || value < field.min || value > field.max) return;
        const before = widget[key] ?? widget.anchor;
        const next: Vec2 = axis === 0 ? [value, before[1]] : [before[0], value];
        if (key === 'anchor_max' && next.some((part, index) => part < widget.anchor[index])) return;
        if (key === 'anchor' && widget.anchor_max) {
            this.workspace.updateWidget(widget.id, {
                anchor: next,
                anchor_max: [Math.max(next[0], widget.anchor_max[0]), Math.max(next[1], widget.anchor_max[1])],
            });
            return;
        }
        this.workspace.updateWidget(widget.id, {[key]: next});
    }

    protected changeBindingSource(widget: UiWidget, source: string): void {
        if (!source) {
            this.workspace.updateWidget(widget.id, {binding: undefined});
        } else if (source === 'gameplay') {
            this.workspace.updateWidget(widget.id, {binding: {source, field: 'value', target: 'score'}});
        } else if (source === 'local_player' || source === 'object' || source === 'scene_binding') {
            const target = source === 'object' ? this.scene()?.entities[0]?.key
                : source === 'scene_binding' ? Object.keys(this.scene()?.bindings ?? {})[0] : undefined;
            if (source !== 'local_player' && !target) {
                this.workspace.error.set(source === 'object' ? 'Add a scene object before choosing this source.' :
                    'Create a scene binding before choosing this source.');
                return;
            }
            const field = widget.binding?.field;
            this.workspace.updateWidget(widget.id, {binding: {source, target,
                field: field && field !== 'value' ? field : (widget.kind === 'progress_bar' ? 'health' : 'grounded')}});
        }
    }

    protected changeGameplayKey(widget: UiWidget, input: HTMLInputElement): void {
        if (!validGameplayKey(input.value)) {
            input.value = widget.binding?.target ?? '';
            this.workspace.error.set('Use 1 to 64 letters A–Z, digits, periods, underscores or hyphens for the gameplay key.');
            return;
        }
        this.changeBindingTarget(widget, input.value);
    }

    protected changeBindingTarget(widget: UiWidget, target: string): void {
        if (widget.binding && target) this.workspace.updateWidget(widget.id, {binding: {...widget.binding, target}});
    }

    protected changeBindingField(widget: UiWidget, field: string): void {
        if (widget.binding && (field === 'grounded' || field === 'speed' || field === 'health')) {
            this.workspace.updateWidget(widget.id, {binding: {...widget.binding, field}});
        }
    }

    protected targets(source: UiBindingSource): readonly SearchPickerOption[] {
        if (source === 'object') return this.objects();
        if (source === 'scene_binding') return this.roles();
        return [];
    }

    protected previewLabel(widget: UiWidget): string {
        switch (widget.binding?.field) {
            case 'grounded': return this.previewGrounded() ? 'Grounded' : 'Airborne';
            case 'speed': return this.previewSpeed().toFixed(1);
            case 'health': return `${this.previewHealth()}/100`;
            default: return widget.text ?? widget.label;
        }
    }

    protected previewValue(widget: UiWidget): number {
        const values: Record<UiBindingField, number> = {
            value: widget.value ?? 0,
            grounded: this.previewGrounded() ? 1 : 0, speed: this.previewSpeed() / 10, health: this.previewHealth() / 100,
        };
        return widget.binding ? values[widget.binding.field] : widget.value ?? 0;
    }

    protected changeValue(widget: UiWidget, value: number): void {
        if (Number.isFinite(value) && value >= 0 && value <= 1) this.workspace.updateWidget(widget.id, {value});
    }

    protected changeAction(widget: UiWidget, action: string): void {
        if (action === 'pause' || action === 'resume' || action === 'restart' || action === 'quit') this.workspace.updateWidget(widget.id, {action});
        else if (!action) this.workspace.updateWidget(widget.id, {action: undefined});
    }

    protected beginDrag(event: PointerEvent, widget: UiWidget, canvas: HTMLElement): void {
        if (event.button !== 0 || this.workspace.pending() || this.dragState() || !(event.currentTarget instanceof HTMLElement)) return;
        const document = this.workspace.document();
        if (!document) return;
        const {width, height} = this.extent();
        const bounds = canvas.getBoundingClientRect();
        if (!(bounds.width > 0 && bounds.height > 0)) return;
        const scale = this.layoutScale(document);
        const target = event.currentTarget;
        this.workspace.selection.set(widget.id);
        target.focus();
        target.setPointerCapture(event.pointerId);
        this.dragState.set({
            widget, document, pointer: event.pointerId, origin: [event.clientX, event.clientY], target,
            unitsPerPixel: [width / bounds.width / scale, height / bounds.height / scale],
        });
        this.delta.set([0, 0]);
    }

    protected advanceDrag(event: PointerEvent): void {
        const drag = this.activeDrag();
        if (!drag || drag.pointer !== event.pointerId) return;
        const [x, y] = drag.widget.offset;
        this.delta.set([
            this.clampOffset(x + Math.round((event.clientX - drag.origin[0]) * drag.unitsPerPixel[0])) - x,
            this.clampOffset(y + Math.round((event.clientY - drag.origin[1]) * drag.unitsPerPixel[1])) - y,
        ]);
    }

    protected finishDrag(event: PointerEvent): void {
        const drag = this.activeDrag();
        if (!drag || drag.pointer !== event.pointerId) return;
        this.advanceDrag(event);
        const offset = this.shiftedOffset(drag.widget);
        this.previewBounds.set(this.displayBounds());
        this.cancelDrag();
        this.workspace.updateWidget(drag.widget.id, {offset});
    }

    private shiftedOffset(widget: UiWidget): Vec2 {
        const [x, y] = widget.offset;
        const [dx, dy] = this.delta();
        return [x + dx, y + dy];
    }

    private layoutScale(document: Drag['document']): number {
        const {width, height} = this.extent();
        return Math.min(width / document.reference_size[0], height / document.reference_size[1]);
    }

    private clampOffset(value: number): number {
        return Math.max(-16_384, Math.min(16_384, value));
    }

    protected cancelDrag(): void {
        const drag = this.dragState();
        this.dragState.set(null);
        this.delta.set([0, 0]);
        if (drag?.target.hasPointerCapture(drag.pointer)) drag.target.releasePointerCapture(drag.pointer);
    }

    protected canvasKey(event: KeyboardEvent, widget: UiWidget): void {
        if (event.key === 'Escape' && this.dragState()) {
            this.cancelDrag();
            event.stopPropagation();
            return;
        }
        if (event.key === 'Delete' && this.currentWidget(widget) && !event.altKey && !event.ctrlKey && !event.metaKey) {
            event.preventDefault();
            event.stopPropagation();
            this.workspace.delete(widget);
            return;
        }
        const movement: Record<string, Vec2 | undefined> = {
            ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0],
        };
        const delta = movement[event.key];
        if (!delta || event.altKey || event.ctrlKey || event.metaKey) return;
        event.preventDefault();
        event.stopPropagation();
        const step = event.shiftKey ? 10 : 1;
        this.workspace.updateWidget(widget.id, {offset: [
            this.clampOffset(widget.offset[0] + delta[0] * step),
            this.clampOffset(widget.offset[1] + delta[1] * step),
        ]});
    }

}
