import {Component, computed, DestroyRef, inject, input, linkedSignal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {validCatalogAssetId} from '../../../../core/editor/asset-identity.models';
import {MATERIAL_FLOATS} from '../../../../core/editor/material-float.models';
import {readSave, saveProblem, writeSave} from './gameplay-saves';
import {cueIssue, encodeCue, kinds, newCue, readCues} from './gameplay-effects';
import {GameplayEffectTimeline} from './gameplay-effect-timeline';

type Settings = Record<string, unknown>;
const variableKinds = [
    {id: 'flag', label: 'Flag'}, {id: 'number', label: 'Number'}, {id: 'text', label: 'Text'},
    {id: 'position', label: 'Position'}, {id: 'items', label: 'Item list'},
];
const gameplayId = /^[A-Za-z0-9_.-]{1,64}$/;

interface VariableDraft {name: string; kind: string; persistent: boolean}

function declarations(raw: unknown): VariableDraft[] | null {
    if (!record(raw) || Object.keys(raw).length > 32) return null;
    const result: VariableDraft[] = [];
    for (const [name, declaration] of Object.entries(raw)) {
        if (!record(declaration) || Object.keys(declaration).some(key => key !== 'kind' && key !== 'persistent')) return null;
        const {kind, persistent = false} = declaration;
        if (typeof kind !== 'string' || !variableKinds.some(item => item.id === kind) || typeof persistent !== 'boolean') return null;
        result.push({name, kind, persistent});
    }
    return result;
}

function record(raw: unknown): raw is Settings {
    return !!raw && typeof raw === 'object' && !Array.isArray(raw);
}

function names(raw: unknown): raw is string[] {
    return Array.isArray(raw) && raw.every(id => typeof id === 'string');
}

interface Entrance {scene: string; name: string; actor: string; marker: string}

function isEntrance(value: unknown): value is Entrance {
    return record(value) && Object.keys(value).length === 4
        && ['scene', 'name', 'actor', 'marker'].every(key => typeof value[key] === 'string');
}

function read(raw: unknown) {
    if (raw == null) raw = {};
    if (!record(raw)) return null;
    const {reduced_motion = false, screen_actions = {}, actions = [], entrances = [], runtime = [], events = [], objects = [], targeting, screens = {}, effects = [], variables = {}} = raw;
    if (typeof reduced_motion !== 'boolean') return null;
    const save = readSave(raw);
    if (!save) return null;
    const typed = declarations(variables);
    if (!Array.isArray(entrances) || entrances.length > 128 || !entrances.every(isEntrance)) return null;
    if (!typed) return null;
    const cues = readCues(effects);
    if (!cues || !record(screens) || Object.keys(screens).length > 16
        || !Object.values(screens).every(validCatalogAssetId)) return null;
    if (!names(actions) || actions.length > 32 || !record(screen_actions)) return null;
    for (const [name, bindings] of Object.entries(screen_actions)) {
        if (!Object.hasOwn(screens, name) || !record(bindings) || Object.entries(bindings).some(([id, source]) =>
            !actions.includes(id) || typeof source !== 'string' || !actions.includes(source))) return null;
    }
    if (!names(runtime) || !names(events) || !names(objects)) return null;
    if (targeting != null && (!record(targeting) || typeof targeting['mask'] !== 'number'
        || typeof targeting['distance'] !== 'number'
        || (targeting['center'] != null && typeof targeting['center'] !== 'boolean')
        || (targeting['exclude'] != null && typeof targeting['exclude'] !== 'string'))) return null;
    const target = record(targeting) ? targeting : {};
    return {
        raw, objects, target, actions,
        draft: {
            save, reduced: reduced_motion,
            entrances: entrances.map(({scene, name, actor, marker}) => ({scene, name, actor, marker})),
            enabled: targeting != null, mask: String(target['mask'] ?? 4294967295),
            distance: String(target['distance'] ?? 100), center: target['center'] === true,
            exclude: String(target['exclude'] ?? ''), runtime: runtime.join('\n'), events: events.join('\n'),
            cues, variables: typed, screens: Object.entries(screens).map(([name, asset]) => ({
                name, asset: String(asset),
                bindings: actions.map(id => ({id, source: String((screen_actions[name] as Settings | undefined)?.[id] ?? id)})),
            })),
        },
    };
}

type Draft = NonNullable<ReturnType<typeof read>>['draft'];
interface Source {generation: number; draft: Draft}
interface Edits {saved: Source; draft: Draft}

function same(a: Draft, b: Draft) {
    return a === b || JSON.stringify(a) === JSON.stringify(b);
}

function list(text: string) {
    return text.split('\n').map(item => item.trim()).filter(Boolean);
}

function issue(draft: Draft, objects: string[], scenes: string[]): string {
    const seen = new Set<string>();
    for (const {name, scene, actor, marker} of draft.entrances) {
        if (!scenes.includes(scene)) return 'Choose a destination scene.';
        if (!gameplayId.test(name)) return 'Choose an entrance ID of 1–64 letters, digits, underscores, periods or hyphens.';
        const key = JSON.stringify([scene, name]);
        if (seen.has(key)) return 'Choose unique entrance IDs within each scene.';
        seen.add(key);
        if (!objects.includes(actor) || !objects.includes(marker) || marker === actor) {
            return 'Choose different declared objects for the actor and arrival marker.';
        }
    }
    if (draft.enabled) {
        if (!/^\d+$/.test(draft.mask) || Number(draft.mask) < 1 || Number(draft.mask) > 4294967295) {
            return 'Enter a whole layer mask from 1 to 4294967295.';
        }
        const distance = Number(draft.distance);
        if (!/^(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i.test(draft.distance)
            || !(Math.fround(distance) > 0 && distance <= 100000)) {
            return 'Enter a positive distance up to 100000.';
        }
        if (draft.exclude && !objects.includes(draft.exclude)) return 'Choose a declared object to exclude.';
    }
    for (const [label, text] of [['Runtime values', draft.runtime], ['Events', draft.events]]) {
        const ids = list(text);
        if (ids.length > 64) return label + ' may have up to 64 IDs.';
        if (new Set(ids).size !== ids.length) return label + ' must have distinct IDs.';
        if (ids.some(id => !gameplayId.test(id))) {
            return label + ' require IDs of 1–64 letters (A–Z or a–z), digits, underscores, periods or hyphens.';
        }
    }
    const runtime = new Set(list(draft.runtime));
    const names = new Set<string>();
    for (const {name, kind} of draft.variables) {
        if (!gameplayId.test(name)) return 'Use a variable ID of 1–64 letters, digits, underscores, periods or hyphens.';
        if (runtime.has(name)) return name + ' is already a runtime integer. Choose a different variable ID.';
        if (names.has(name)) return 'Use distinct variable IDs.';
        if (!variableKinds.some(item => item.id === kind)) return 'Choose a variable type.';
        names.add(name);
    }
    const problem = saveProblem(draft.save, draft.variables, runtime);
    if (problem) return problem;
    const events = list(draft.events);
    for (const [index, cue] of draft.cues.entries()) {
        const message = cueIssue(cue, events, objects, runtime);
        if (message) return 'Cue ' + (index + 1) + ' — ' + message;
    }
    if (new Set(draft.screens.map(screen => screen.name)).size !== draft.screens.length) return 'Use distinct screen IDs.';
    for (const screen of draft.screens) {
        if (!gameplayId.test(screen.name)) return 'Use a screen ID of 1–64 letters, digits, underscores, periods or hyphens.';
        if (!validCatalogAssetId(screen.asset)) return 'Choose a UI document for each screen.';
    }
    return '';
}

@Component({
    selector: 'editor-project-gameplay-settings',
    imports: [FormField, GameplayEffectTimeline],
    templateUrl: './project-gameplay-settings.html',
    styleUrls: ['./builder-fields.scss', './project-gameplay-settings.scss'],
})
export class ProjectGameplaySettings {
    readonly disabled = input(false);
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    private readonly snapshot = this.editor.snapshot;
    private readonly settings = computed(() => read(this.snapshot()?.project.gameplay_settings));
    protected readonly routes = computed(() => this.snapshot()?.project.scene_routes ?? []);
    protected readonly scenes = computed(() => this.snapshot()?.project.scenes.map(scene => scene.id) ?? []);
    protected readonly actions = computed(() => this.settings()?.actions ?? []);
    protected readonly objects = computed(() => this.settings()?.objects ?? []);
    protected readonly blocked = computed(() => {
        if (this.snapshot()?.project.gameplay_module !== 'project') return 'Select Project gameplay in Scene settings.';
        return this.settings() ? '' : 'These gameplay settings cannot be edited here. Existing values are unchanged.';
    });
    private readonly source = computed<Source>(() => ({
        generation: this.editor.workspaceGeneration(),
        draft: (this.settings() ?? read({})!).draft,
    }), {equal: (a, b) => a.generation === b.generation && same(a.draft, b.draft)});
    private readonly edits = linkedSignal<Source, Edits>({
        source: this.source,
        computation: (source, previous) => {
            if (previous?.source.generation === source.generation && !same(previous.value.saved.draft, previous.value.draft)
                && !same(previous.value.draft, source.draft)) return previous.value;
            return {saved: source, draft: source.draft};
        },
    });
    protected readonly fields = form(this.edits).draft;
    protected readonly frequency = computed(() => this.snapshot()?.project.fixed_hz ?? 60);
    protected readonly generation = this.editor.workspaceGeneration;
    protected readonly kinds = kinds;
    protected readonly variableKinds = variableKinds;
    protected readonly materials = MATERIAL_FLOATS;
    protected readonly runtimeKeys = computed(() => list(this.edits().draft.runtime));
    protected readonly events = computed(() => [...new Set(list(this.edits().draft.events))]);
    protected readonly documents = computed(() => this.editor.catalogueFiles().filter(file =>
        file.kind === 'ui_document' && validCatalogAssetId(file.asset_id)));
    protected readonly missing = computed(() => this.edits().draft.screens.map(screen =>
        !!screen.asset && !this.documents().some(doc => doc.asset_id === screen.asset)));
    protected readonly dirty = computed(() => !same(this.edits().saved.draft, this.edits().draft));
    protected readonly problem = computed(() => {
        if (!same(this.source().draft, this.edits().saved.draft)) {
            return 'Settings changed elsewhere. Copy your edits and reset to the project before applying.';
        }
        return issue(this.edits().draft, this.objects(), this.scenes());
    });
    private readonly pending = linkedSignal({source: this.editor.workspaceGeneration, computation: (): symbol | null => null});
    private readonly revision = computed(() => this.editor.workspaceGeneration() + ':' + this.snapshot()?.revision);
    protected readonly error = linkedSignal({source: this.revision, computation: () => ''});
    protected readonly notice = linkedSignal({source: this.revision, computation: () => ''});
    protected readonly inactive = computed(() => this.disabled() || !!this.pending());

    protected addRename(): void {
        this.fields.save.renames().value.update(rows => [...rows, {version: '', typed: false, before: '', after: ''}]);
    }

    protected removeRename(index: number): void {
        this.fields.save.renames().value.update(rows => rows.filter((_, i) => i !== index));
    }

    protected addVariable(): void {
        const variables = this.fields.variables().value;
        if (variables().length < 32) variables.update(items => [...items, {name: '', kind: 'flag', persistent: false}]);
    }

    protected removeVariable(index: number): void {
        this.fields.variables().value.update(items => items.filter((_, i) => i !== index));
    }

    protected exportEffects(): void {
        if (this.problem() || this.inactive()) return;
        const effects = this.edits().draft.cues.map(encodeCue);
        const data = JSON.stringify({schema_version: 1, effects}, null, 2);
        const url = URL.createObjectURL(new Blob([data], {type: 'application/json'}));
        const link = document.createElement('a');
        link.href = url;
        link.download = 'gameplay.effects.json';
        link.click();
        setTimeout(() => URL.revokeObjectURL(url), 1000);
    }

    protected async importEffects(input: HTMLInputElement): Promise<void> {
        const file = input.files?.[0];
        input.value = '';
        if (!file || this.inactive()) return;
        const before = this.edits();
        try {
            if (file.size > 128 * 1024) throw new Error('Effect assets may contain up to 128 KiB.');
            const raw: unknown = JSON.parse(await file.text());
            if (this.destroy.destroyed || this.inactive() || this.edits() !== before) return;
            const cues = record(raw) && raw['schema_version'] === 1 && Object.keys(raw).length === 2
                ? readCues(raw['effects']) : null;
            if (!cues?.length || before.draft.cues.length + cues.length > 64) {
                throw new Error('Use a version 1 effect asset and keep the combined timeline within 64 cues.');
            }
            this.fields.cues().value.update(items => [...items, ...cues]);
            this.error.set('');
            this.notice.set('Imported cues into the draft. Check event and object bindings before applying.');
        } catch (error) {
            if (this.edits() === before) this.error.set(error instanceof Error ? error.message : String(error));
        }
    }

    protected addCue(): void {
        const cues = this.fields.cues().value;
        if (cues().length < 64 && this.events().length) {
            cues.update(items => [...items, newCue(this.events()[0], this.objects()[0] ?? '')]);
        }
    }

    protected removeCue(index: number): void {
        this.fields.cues().value.update(items => items.filter((_, i) => i !== index));
    }

    protected addEntrance(): void {
        const entrances = this.fields.entrances().value;
        if (entrances().length < 128) entrances.update(items => [...items, {scene: '', name: '', actor: '', marker: ''}]);
    }

    protected removeEntrance(index: number): void {
        this.fields.entrances().value.update(items => items.filter((_, i) => i !== index));
    }

    protected addScreen(): void {
        const screens = this.fields.screens().value;
        if (screens().length < 16) screens.update(items => [...items, {name: '', asset: '', bindings: this.actions().map(id => ({id, source: id}))}]);
    }

    protected removeScreen(index: number): void {
        this.fields.screens().value.update(items => items.filter((_, i) => i !== index));
    }

    canLeaveProject(): boolean {
        if (this.pending()) return false;
        if (!this.dirty()) return true;
        this.error.set('Apply your gameplay edits or reset to the project before leaving.');
        return false;
    }

    protected reset(): void {
        const saved = this.source();
        this.edits.set({saved, draft: saved.draft});
        this.error.set('');
        this.notice.set('');
    }

    protected async apply(): Promise<void> {
        const snapshot = this.snapshot();
        const settings = this.settings();
        if (!snapshot || snapshot.mode !== 'edit' || snapshot.transaction !== null || this.inactive()
            || this.blocked() || !settings || !this.dirty() || this.problem()) return;
        const {draft, saved} = this.edits();
        const next = {...settings.raw};
        if (JSON.stringify(draft.save) !== JSON.stringify(saved.draft.save)) writeSave(next, draft.save);
        if (draft.reduced !== saved.draft.reduced) next['reduced_motion'] = draft.reduced;
        if (JSON.stringify(draft.variables) !== JSON.stringify(saved.draft.variables)) {
            next['variables'] = Object.fromEntries(draft.variables.map(({name, kind, persistent}) =>
                [name, persistent ? {kind, persistent} : {kind}]));
        }
        if (draft.entrances.length || saved.draft.entrances.length) {
            next['entrances'] = draft.entrances.map(({scene, name, actor, marker}) => ({scene, name, actor, marker}));
        }
        if (draft.cues.length || saved.draft.cues.length) next['effects'] = draft.cues.map(encodeCue);
        if (draft.screens.length || saved.draft.screens.length) {
            const routes = draft.screens.map(screen => [screen.name, Object.fromEntries(
                screen.bindings.filter(row => row.id !== row.source).map(row => [row.id, row.source]),
            )] as const).filter(([, bindings]) => Object.keys(bindings).length);
            if (routes.length) next['screen_actions'] = Object.fromEntries(routes);
            else delete next['screen_actions'];
            next['screens'] = Object.fromEntries(draft.screens.map(screen => [screen.name, screen.asset]));
        }
        for (const field of ['events', 'runtime'] as const) {
            if (draft[field] !== saved.draft[field]) next[field] = list(draft[field]);
        }
        if (draft.enabled) {
            const target: Settings = {...settings.target, mask: Number(draft.mask), distance: Number(draft.distance), center: draft.center};
            if (draft.exclude) target['exclude'] = draft.exclude;
            else delete target['exclude'];
            next['targeting'] = target;
        } else delete next['targeting'];
        const token = Symbol();
        this.pending.set(token);
        this.error.set('');
        this.notice.set('');
        const current = () => !this.destroy.destroyed && this.pending() === token;
        try {
            const result = await this.editor.execute({
                type: 'set_project', project: {...snapshot.project, gameplay_settings: next},
            }, saved.generation, snapshot.revision);
            if (current() && result.revision === this.snapshot()?.revision) {
                this.reset();
                this.notice.set('Gameplay settings applied. Use Save All to keep your changes.');
            }
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.pending.set(null);
        }
    }
}
