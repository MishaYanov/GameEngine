import type {Vec2, Vec4} from './editor.models';

export const UI_WIDGET_KINDS = [
    ['panel', 'Panel'], ['label', 'Label'], ['image', 'Image'], ['progress_bar', 'Progress Bar'],
    ['button', 'Button'], ['crosshair', 'Crosshair'],
] as const;

export type UiWidgetKind = typeof UI_WIDGET_KINDS[number][0];
export type UiAction = 'pause' | 'resume' | 'restart' | 'quit';
export type UiSlot = 'hud' | 'pause';
export type UiBindingSource = 'local_player' | 'object' | 'scene_binding' | 'gameplay';
export type UiBindingField = 'grounded' | 'speed' | 'health' | 'value';

export function validGameplayKey(key: string): boolean {
    return /^[A-Za-z0-9_.-]{1,64}$/.test(key);
}

export interface UiBinding {
    readonly source: UiBindingSource;
    readonly target?: string;
    readonly field: UiBindingField;
}

export interface UiWidget {
    readonly id: string;
    readonly label: string;
    readonly kind: UiWidgetKind;
    readonly parent?: string;
    readonly anchor: Vec2;
    readonly anchor_max?: Vec2;
    readonly pivot: Vec2;
    readonly offset: Vec2;
    readonly size: Vec2;
    readonly color: Vec4;
    readonly visible?: boolean;
    readonly text?: string;
    readonly image?: string;
    readonly value?: number;
    readonly binding?: UiBinding;
    readonly action?: UiAction;
    readonly script?: string;
}

export interface UiDocument {
    readonly schema_version: 1;
    readonly reference_size: Vec2;
    readonly widgets: readonly UiWidget[];
}

export interface UiDocumentAsset {
    readonly id: string;
    readonly path: string;
    readonly fingerprint: string;
}

export interface UiDocumentRecord extends UiDocumentAsset {
    readonly document: UiDocument;
}

export interface UiWidgetPreview {
    readonly id: string;
    readonly rect: Vec4;
    readonly clip: Vec4;
}

export const EMPTY_UI_DOCUMENT: UiDocument = {schema_version: 1, reference_size: [1920, 1080], widgets: []};

type JsonRecord = Record<string, unknown>;

function record(value: unknown): value is JsonRecord {
    return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function vector(value: unknown, length: number): boolean {
    return Array.isArray(value) && value.length === length && value.every(item => Number.isFinite(item));
}

function isUiWidget(value: unknown): value is UiWidget {
    return record(value) && typeof value['id'] === 'string' && typeof value['label'] === 'string' &&
        UI_WIDGET_KINDS.some(([kind]) => kind === value['kind']) &&
        ['anchor', 'pivot', 'offset', 'size'].every(key => vector(value[key], 2)) && vector(value['color'], 4) &&
        (value['anchor_max'] == null || vector(value['anchor_max'], 2)) &&
        (value['binding'] == null || isBinding(value['binding'])) &&
        ['parent', 'text', 'image', 'script'].every(key => value[key] == null || typeof value[key] === 'string') &&
        (value['visible'] == null || typeof value['visible'] === 'boolean') &&
        (value['value'] == null || Number.isFinite(value['value'])) &&
        (value['action'] == null || ['pause', 'resume', 'restart', 'quit'].includes(String(value['action'])));
}

function isBinding(value: unknown): value is UiBinding {
    if (!record(value)) return false;
    if (value['source'] === 'gameplay') {
        return value['field'] === 'value' && typeof value['target'] === 'string' && validGameplayKey(value['target']);
    }
    return ['local_player', 'object', 'scene_binding'].includes(String(value['source'])) &&
        ['grounded', 'speed', 'health'].includes(String(value['field'])) &&
        (value['target'] == null || typeof value['target'] === 'string');
}

function isUiDocument(value: unknown): value is UiDocument {
    return record(value) && value['schema_version'] === 1 && vector(value['reference_size'], 2) &&
        Array.isArray(value['widgets']) && value['widgets'].every(isUiWidget);
}

function isUiDocumentAsset(value: unknown): value is UiDocumentAsset {
    return record(value) && typeof value['id'] === 'string' && typeof value['path'] === 'string' &&
        typeof value['fingerprint'] === 'string';
}

function invalidResponse(): never {
    throw new Error('The editor returned an invalid UI Document response.');
}

export function readUiCatalog(value: unknown): readonly UiDocumentAsset[] {
    return Array.isArray(value) && value.every(isUiDocumentAsset) ? value : invalidResponse();
}

export function readUiRecord(value: unknown): UiDocumentRecord {
    if (!record(value) || !isUiDocumentAsset(value) || !isUiDocument(value['document'])) return invalidResponse();
    return {...value, document: value['document']};
}

function isPreview(value: unknown): value is UiWidgetPreview {
    return record(value) && typeof value['id'] === 'string' && vector(value['rect'], 4) && vector(value['clip'], 4);
}

export function readUiPreview(value: unknown): readonly UiWidgetPreview[] {
    return Array.isArray(value) && value.every(isPreview) ? value : invalidResponse();
}
