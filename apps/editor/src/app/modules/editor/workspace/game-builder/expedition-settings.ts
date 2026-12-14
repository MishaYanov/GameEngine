import {Component, computed, DestroyRef, inject, input, linkedSignal, output} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import type {EditorCommand, GameplayModuleDescriptor, ProjectData, SceneEntity} from '../../../../core/editor/editor.models';
import {GAME_KEYS, DEFAULT_GAME_INPUT, validateGameInput, type GameInputProfile} from '../../../../core/game-input/game-input.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import type {BuilderTool} from './game-builder.models';

const defaults = {
    keeper_name: 'Mira',
    greeting: 'Our last caravan is still out there. Light the beacon to guide them home.',
    ending: 'The caravan follows your light home. You are now a keeper of the Crossroads.',
    day_seconds: 120, max_health: 100, resource_target: 2, schedules: true, weather: true, wildlife: true,
};
const actions = [
    {id: 'interact', label: 'Interact', key: 'e'},
    {id: 'inventory', label: 'Inventory', key: 'i'},
    {id: 'heal', label: 'Heal', key: 'h'},
] as const;
const textLimits = [
    ['keeper_name', 'Keeper name', 24], ['greeting', 'Greeting', 96], ['ending', 'Ending', 128],
] as const;
const required = new Set(['keeper', 'timber', 'oil', 'beacon']);

function knownSettings(raw: unknown): raw is Partial<typeof defaults> {
    return !!raw && typeof raw === 'object' && !Array.isArray(raw)
        && Object.entries(raw).every(([key, value]) => Object.hasOwn(defaults, key)
            && typeof value === typeof defaults[key as keyof typeof defaults]);
}

function draftFor(project: ProjectData | undefined, usesAsset: boolean) {
    const raw = project?.gameplay_settings;
    const settings = {...defaults, ...(knownSettings(raw) ? raw : {})};
    const bindings = usesAsset ? undefined : project?.input_profile?.actions;
    const binding = (id: string, fallback: string) => bindings?.find(entry => entry.id === id)?.key ?? fallback;
    return {
        ...settings,
        day_seconds: String(settings.day_seconds),
        max_health: String(settings.max_health),
        resource_target: String(settings.resource_target),
        keys: {interact: binding('interact', 'e'), inventory: binding('inventory', 'i'), heal: binding('heal', 'h')},
    };
}

type Draft = ReturnType<typeof draftFor>;
interface Source { generation: number; usesAsset: boolean; draft: Draft }
interface Edits { saved: Source; draft: Draft }

function sameDraft(a: Draft, b: Draft): boolean {
    return a === b || JSON.stringify(a) === JSON.stringify(b);
}

function changed(edits: Edits): boolean {
    return !sameDraft(edits.draft, edits.saved.draft);
}

function updateInput(profile: GameInputProfile, keys: Draft['keys']): GameInputProfile {
    const bindings = [...profile.actions ?? []];
    for (const {id} of actions) {
        const index = bindings.findIndex(entry => entry.id === id);
        if (index >= 0) bindings[index] = {...bindings[index], key: keys[id]};
        else bindings.push({id, key: keys[id]});
    }
    return {...profile, actions: bindings};
}

function validation(draft: Draft, profile: GameInputProfile | null): string | null {
    const encoder = new TextEncoder();
    for (const [key, label, limit] of textLimits) {
        const value = draft[key];
        if (!value.trim() || /[\p{Cc}\p{Zl}\p{Zp}\p{Cs}]/u.test(value) || encoder.encode(value).length > limit) {
            return label + ' must be one line of 1–' + limit + ' UTF-8 bytes.';
        }
    }
    const whole = (text: string, min: number, max: number) =>
        /^\d+$/.test(text) && Number(text) >= min && Number(text) <= max;
    if (!whole(draft.day_seconds, 20, 3600)) return 'Day length must be 20–3600 whole seconds.';
    if (!whole(draft.max_health, 10, 1000)) return 'Health must be a whole number from 10 to 1000.';
    if (!['1', '2'].includes(draft.resource_target)) return 'Choose how much fuel the beacon requires.';
    if (!profile) return null;
    if (new Set(Object.values(draft.keys)).size !== actions.length) return 'Use different keys for expedition actions.';
    for (const {id, label} of actions) {
        const key = draft.keys[id];
        if (Object.values(profile.movement).includes(key)) return label + ' uses a movement key. Choose another key.';
        const conflict = profile.actions?.find(entry => entry.key === key && entry.id !== id);
        if (conflict) return label + ' shares a key with ' + conflict.id + '. Choose another key.';
    }
    return validateGameInput(profile);
}

function compatible(entity: SceneEntity, role: string): boolean {
    if (entity.active === false || entity.parent != null || entity.character_controller ||
        entity.player_controller?.enabled || entity.terrain_tile || entity.water_surface) return false;
    if (role !== 'camp' && role !== 'beacon' && entity.collider && entity.collision_enabled !== false) return false;
    return !['timber', 'oil', 'herbs', 'beacon'].includes(role) || entity.renderable;
}

@Component({
    selector: 'editor-expedition-settings',
    imports: [FormField, EditorSearchPicker],
    templateUrl: './expedition-settings.html',
    styleUrls: ['./builder-fields.scss', './expedition-settings.scss'],
})
export class ExpeditionSettings {
    readonly module = input.required<GameplayModuleDescriptor>();
    readonly disabled = input(false);
    readonly canOpen = input<(tool: BuilderTool) => boolean>(() => true);
    readonly toolRequested = output<BuilderTool>();
    readonly inputActionsAvailable = input(false);
    readonly inputActionsRequested = output<{assetId: string; workspaceGeneration: number}>();
    readonly setupRequested = output<void>();

    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    private readonly snapshot = this.editor.snapshot;
    protected readonly project = computed(() => this.snapshot()?.project);
    protected readonly startup = computed(() => this.snapshot()?.active_scene_id === this.project()?.startup_scene_id);
    protected readonly enabled = computed(() => this.project()?.gameplay_module === this.module().id);
    protected readonly player = computed(() => this.snapshot()?.document.entities.find(entity =>
        entity.active !== false && entity.player_controller?.enabled && entity.player_controller.settings.local));
    protected readonly inputAsset = computed(() => {
        const ref = this.player()?.player_controller?.settings.input;
        return ref?.kind === 'asset' ? ref.asset_id : null;
    });
    protected readonly blocked = computed(() => {
        const project = this.project();
        if (!project || !this.startup()) return 'Open the startup scene to configure its expedition.';
        if (project.gameplay_module && !this.enabled()) return 'Another gameplay module is active. Review the module in Scene settings first.';
        const raw = project.gameplay_settings;
        if (raw != null && !knownSettings(raw)) {
            return 'The project contains incompatible settings. They will be kept unchanged.';
        }
        return null;
    });

    // This draft belongs to the project. A binding edit, selection or scene
    // switch shouldn't discard it. Never overwrite a concurrent settings edit.
    private readonly source = computed<Source>(() => {
        const usesAsset = this.inputAsset() !== null;
        return {generation: this.editor.workspaceGeneration(), usesAsset, draft: draftFor(this.project(), usesAsset)};
    }, {equal: (a, b) => a.generation === b.generation && a.usesAsset === b.usesAsset && sameDraft(a.draft, b.draft)});
    private readonly edits = linkedSignal<Source, Edits>({
        source: this.source,
        computation: (source, previous) => {
            if (previous?.source.generation === source.generation && changed(previous.value) &&
                !sameDraft(previous.value.draft, source.draft)) return previous.value;
            return {draft: source.draft, saved: source};
        },
    });
    protected readonly fields = form(this.edits).draft;
    protected readonly dirty = computed(() => changed(this.edits()));
    protected readonly keys = computed(() => {
        const custom = [...new Set(Object.values(this.source().draft.keys))]
            .filter(code => !GAME_KEYS.some(item => code === item.key));
        return [...GAME_KEYS, ...custom.map(key => ({key, label: key}))];
    });
    protected readonly actions = actions;
    private readonly profile = computed(() => this.inputAsset() ? null :
        updateInput(this.project()?.input_profile ?? DEFAULT_GAME_INPUT, this.edits().draft.keys));
    protected readonly problem = computed(() => {
        const {saved, draft} = this.edits();
        if (saved.usesAsset !== this.source().usesAsset || !sameDraft(saved.draft, this.source().draft)) {
            return 'Settings changed elsewhere. Copy your edits and reset to the current project before applying.';
        }
        return validation(draft, this.profile());
    });
    private readonly context = computed(() => this.editor.workspaceGeneration() + ':' + this.snapshot()?.active_scene_id);
    private readonly revision = computed(() => this.context() + ':' + this.snapshot()?.revision);
    private readonly request = linkedSignal({source: this.context, computation: (): symbol | null => null});
    protected readonly pending = computed(() => this.request() !== null);
    protected readonly notice = linkedSignal({source: this.revision, computation: () => ''});
    protected readonly error = linkedSignal({source: this.revision, computation: () => ''});
    protected readonly inactive = computed(() => this.disabled() || this.pending() || !!this.blocked());

    protected readonly roles = computed(() => {
        const scene = this.snapshot()?.document;
        const roles = this.module().default_roles;
        const assigned = new Set(roles.map(role => scene?.bindings[role.name]).filter(Boolean));
        return roles.map(role => {
            const current = scene?.bindings[role.name];
            const candidates = scene?.entities.filter(entity =>
                (entity.key === current || !assigned.has(entity.key)) && compatible(entity, role.name)) ?? [];
            return {
                ...role,
                required: required.has(role.name),
                current: current ?? null,
                valid: !!current && candidates.some(entity => entity.key === current)
                    && roles.every(other => role === other || scene?.bindings[other.name] !== current),
                options: candidates.map(entity => ({id: entity.key, label: entity.name, description: entity.key})),
            };
        });
    });
    protected readonly missing = computed(() => this.roles().filter(role => !role.valid && (role.required || role.current)));

    canLeaveProject(): boolean {
        if (this.pending()) return false;
        if (!this.dirty()) return true;
        this.error.set('Apply your expedition edits or reset to the project before leaving.');
        return false;
    }

    protected openInputAsset(assetId: string): void {
        if (!this.inactive() && this.inputActionsAvailable() && assetId === this.inputAsset()) {
            this.inputActionsRequested.emit({assetId, workspaceGeneration: this.editor.workspaceGeneration()});
        }
    }

    protected reset(): void {
        const saved = this.source();
        this.edits.set({draft: saved.draft, saved});
        this.error.set('');
        this.notice.set('');
    }

    protected async apply(): Promise<void> {
        const project = this.project();
        if (!project || this.inactive() || this.problem()) return;
        const {keys: _, ...options} = this.edits().draft;
        const profile = this.profile();
        const settings = {
            ...options, day_seconds: Number(options.day_seconds), max_health: Number(options.max_health),
            resource_target: Number(options.resource_target),
        };
        await this.commit({
            type: 'set_project',
            project: {...project, gameplay_module: this.module().id, gameplay_settings: settings,
                ...(profile && {input_profile: profile})},
        }, 'Expedition settings applied. Use Save All to keep your changes.');
    }

    protected async bind(name: string, key: string): Promise<void> {
        const snapshot = this.snapshot();
        const role = this.roles().find(option => option.name === name);
        if (!snapshot || !role || this.inactive() || (role.current ?? '') === key ||
            (key && !role.options.some(option => option.id === key))) return;
        await this.commit({
            type: 'set_scene_binding', scene_id: snapshot.active_scene_id, name,
            target: key ? {kind: 'assign', key} : {kind: 'clear'},
        }, role.label + ' updated. Use Save All to keep scene changes.');
    }

    private async commit(command: EditorCommand, message: string): Promise<void> {
        const snapshot = this.snapshot();
        if (!snapshot || snapshot.mode !== 'edit' || snapshot.transaction !== null) return;
        const generation = this.editor.workspaceGeneration();
        const token = Symbol();
        this.request.set(token);
        const current = () => !this.destroy.destroyed && this.request() === token;
        this.error.set('');
        this.notice.set('');
        try {
            const applied = await this.editor.execute(command, generation, snapshot.revision);
            if (current() && applied.revision === this.snapshot()?.revision) {
                if (command.type === 'set_project') this.reset();
                this.notice.set(message);
            }
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.request.set(null);
        }
    }
}
