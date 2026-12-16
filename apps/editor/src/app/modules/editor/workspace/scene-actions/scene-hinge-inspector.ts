import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal, untracked} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {parseF32} from '../../../../core/editor/authoring-number';
import type {EntityKey, SceneEntity, SceneId, Vec3} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import type {RigidBodyHinge, RigidBodyScene, SceneRigidBody} from '../../../../core/editor/rigid-body.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {SceneEditingService} from '../scene-editing.service';

interface Scope {
    readonly scene: SceneId;
    readonly generation: number;
}

interface BodyChoice {
    readonly body: SceneRigidBody;
    readonly entity: SceneEntity;
}

interface VectorDraft {
    x: string;
    y: string;
    z: string;
}

interface HingeDraft {
    body1: EntityKey | null;
    body2: EntityKey | null;
    local_anchor1: VectorDraft;
    local_anchor2: VectorDraft;
    local_axis: VectorDraft;
    limited: boolean;
    minimum: string;
    maximum: string;
    motorized: boolean;
    target: string;
    stiffness: string;
    damping: string;
    max_force: string;
}

const vectors = [
    {key: 'local_anchor1', label: 'Body A anchor', unit: ' (m)'},
    {key: 'local_anchor2', label: 'Body B anchor', unit: ' (m)'},
    {key: 'local_axis', label: 'Axis', unit: ''},
] as const;
const axes = [{key: 'x', label: 'X'}, {key: 'y', label: 'Y'}, {key: 'z', label: 'Z'}] as const;
const motorFields = [
    {key: 'stiffness', label: 'Stiffness'}, {key: 'damping', label: 'Damping'}, {key: 'max_force', label: 'Maximum force'},
] as const;
const anchorLimit = 1_000_000;
const motorLimit = 100_000;
const hingeLimit = 128;
const radiansPerDegree = Math.PI / 180;
const up: Vec3 = [0, 1, 0];
const origin: Vec3 = [0, 0, 0];

function hingeKey({body1, body2}: Pick<RigidBodyHinge, 'body1' | 'body2'>): string {
    return JSON.stringify(body1 < body2 ? [body1, body2] : [body2, body1]);
}

function vectorDraft([x, y, z]: Vec3): VectorDraft {
    return {x: String(x), y: String(y), z: String(z)};
}

function degrees(radians: number): string {
    const angle = Number((radians / radiansPerDegree).toFixed(6));
    return String(Math.max(-180, Math.min(180, angle)));
}

function readNumber(raw: string, label: string, minimum: number, maximum: number): number {
    const value = parseF32(raw);
    if (value === null || value < minimum || value > maximum) {
        throw new Error(label + ' must be between ' + minimum + ' and ' + maximum + '.');
    }
    return value;
}

function readVector(draft: VectorDraft, label: string, limit: number): Vec3 {
    return [
        readNumber(draft.x, label + ' X', -limit, limit),
        readNumber(draft.y, label + ' Y', -limit, limit),
        readNumber(draft.z, label + ' Z', -limit, limit),
    ];
}

function readAngle(raw: string, label: string, existing?: number): number {
    const entered = readNumber(raw, label, -180, 180);
    return existing !== undefined && raw === degrees(existing) ? existing : entered * radiansPerDegree;
}

function readHinge(draft: HingeDraft, body1: EntityKey, body2: EntityKey, existing?: RigidBodyHinge): RigidBodyHinge {
    const local_anchor1 = readVector(draft.local_anchor1, 'Body A anchor', anchorLimit);
    const local_anchor2 = readVector(draft.local_anchor2, 'Body B anchor', anchorLimit);
    const local_axis = readVector(draft.local_axis, 'Axis', 1);
    if (!local_axis.some(axis => Math.fround(axis * axis) > 0)) throw new Error('Enter a nonzero axis direction.');

    const minimum = draft.limited ? readAngle(draft.minimum, 'Minimum angle', existing?.limits?.[0]) : -Math.PI;
    const maximum = draft.limited ? readAngle(draft.maximum, 'Maximum angle', existing?.limits?.[1]) : Math.PI;
    if (Math.fround(maximum) < Math.fround(minimum)) throw new Error('Maximum angle must be at least the minimum angle.');

    const target = draft.motorized ? readAngle(draft.target, 'Target angle', existing?.motor?.target_angle) : 0;
    if (draft.motorized && (Math.fround(target) < Math.fround(minimum) || Math.fround(target) > Math.fround(maximum))) {
        throw new Error('Target angle must be within the hinge limits.');
    }
    const motor = draft.motorized ? {
        target_angle: target,
        stiffness: readNumber(draft.stiffness, 'Stiffness', 0, motorLimit),
        damping: readNumber(draft.damping, 'Damping', 0, motorLimit),
        max_force: readNumber(draft.max_force, 'Maximum force', 0, motorLimit),
    } : null;
    return {body1, body2, local_anchor1, local_anchor2, local_axis, limits: draft.limited ? [minimum, maximum] : null, motor};
}

// Engine root rotations use intrinsic XYZ. A body-local anchor is in metres, independent of object scale.
function rotate(vector: Vec3, rotation: Vec3, inverse = false): Vec3 {
    const result: [number, number, number] = [...vector];
    for (const axis of inverse ? ([0, 1, 2] as const) : ([2, 1, 0] as const)) {
        const a = (axis + 1) % 3, b = (axis + 2) % 3;
        const angle = inverse ? -rotation[axis] : rotation[axis];
        const cos = Math.cos(angle), sin = Math.sin(angle);
        const u = result[a], v = result[b];
        result[a] = u * cos - v * sin;
        result[b] = u * sin + v * cos;
    }
    return result;
}

function add([x, y, z]: Vec3, [a, b, c]: Vec3): Vec3 {
    return [x + a, y + b, z + c];
}

function subtract([x, y, z]: Vec3, [a, b, c]: Vec3): Vec3 {
    return [x - a, y - b, z - c];
}

function toLocal(entity: SceneEntity, point: Vec3): Vec3 {
    return rotate(subtract(point, entity.transform.position), entity.transform.rotation, true);
}

function midpointAnchors(first?: SceneEntity, second?: SceneEntity): Pick<HingeDraft, 'local_anchor1' | 'local_anchor2'> {
    if (!first || !second) return {local_anchor1: vectorDraft(origin), local_anchor2: vectorDraft(origin)};
    const [x, y, z] = add(first.transform.position, second.transform.position);
    const center: Vec3 = [x / 2, y / 2, z / 2];
    return {local_anchor1: vectorDraft(toLocal(first, center)), local_anchor2: vectorDraft(toLocal(second, center))};
}

function initialDraft(existing: RigidBodyHinge | undefined, first?: BodyChoice, second?: BodyChoice): HingeDraft {
    return {
        body1: existing?.body1 ?? first?.body.entity ?? null,
        body2: existing?.body2 ?? second?.body.entity ?? null,
        ...(existing ? {local_anchor1: vectorDraft(existing.local_anchor1), local_anchor2: vectorDraft(existing.local_anchor2)}
            : midpointAnchors(first?.entity, second?.entity)),
        local_axis: vectorDraft(existing?.local_axis ?? up),
        limited: !!existing?.limits,
        minimum: existing?.limits ? degrees(existing.limits[0]) : '-90',
        maximum: existing?.limits ? degrees(existing.limits[1]) : '90',
        motorized: !!existing?.motor,
        target: existing?.motor ? degrees(existing.motor.target_angle) : '0',
        stiffness: String(existing?.motor?.stiffness ?? 50),
        damping: String(existing?.motor?.damping ?? 5),
        max_force: String(existing?.motor?.max_force ?? 100),
    };
}

function sameHinge(a: RigidBodyHinge, b: RigidBodyHinge): boolean {
    const values = (hinge: RigidBodyHinge) => {
        const {local_anchor1, local_anchor2, local_axis, limits, motor} = hinge;
        return [
            ...local_anchor1, ...local_anchor2, ...local_axis, ...(limits ?? [NaN, NaN]),
            ...(motor ? [motor.target_angle, motor.stiffness, motor.damping, motor.max_force] : [NaN, NaN, NaN, NaN]),
        ].map(Math.fround);
    };
    const right = values(b);
    return a.body1 === b.body1 && a.body2 === b.body2 && values(a).every((value, index) =>
        value === right[index] || (Number.isNaN(value) && Number.isNaN(right[index])));
}

@Component({
    selector: 'editor-scene-hinge-inspector',
    imports: [DecimalField, DecimalValidation, EditorSearchPicker, FormField],
    templateUrl: './scene-hinge-inspector.html',
    styleUrl: './scene-hinge-inspector.scss',
})
export class SceneHingeInspector {
    readonly editable = input(false);

    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly snapshot = this.editor.snapshot;
    protected readonly supported = computed(() => this.editor.capabilities()?.commands?.some(
        command => command.name === 'set_project',
    ) ?? false);
    private readonly scope = computed<Scope | null>(() => {
        const scene = this.snapshot()?.active_scene_id;
        return scene === undefined ? null : {scene, generation: this.editor.workspaceGeneration()};
    }, {equal: (a, b) => a?.generation === b?.generation && a?.scene === b?.scene});
    private readonly physics = computed(() =>
        this.snapshot()?.project.rigid_body_scenes?.find(scene => scene.scene_id === this.scope()?.scene));
    private readonly choices = computed(() => {
        const entities = new Map(this.snapshot()?.document.entities.map(entity => [entity.key, entity]));
        return this.physics()?.bodies.flatMap(body => {
            const entity = entities.get(body.entity);
            return entity ? [{body, entity}] : [];
        }) ?? [];
    });
    protected readonly bodyOptions = computed(() => this.choices().map(({body, entity}) => ({
        id: entity.key, label: entity.name || entity.key,
        description: body.settings.body_type[0].toUpperCase() + body.settings.body_type.slice(1) + ' · ' + entity.key,
    })));
    private readonly hinges = computed(() => this.physics()?.hinges ?? []);
    protected readonly hingeOptions = computed(() => {
        const names = new Map(this.bodyOptions().map(option => [option.id, option.label]));
        return this.hinges().map(hinge => ({
            id: hingeKey(hinge),
            label: (names.get(hinge.body1) ?? hinge.body1) + ' ↔ ' + (names.get(hinge.body2) ?? hinge.body2),
        }));
    });
    private readonly selectedKey = linkedSignal({source: this.scope, computation: (): string | null => null});
    private readonly existing = computed(() => this.hinges().find(hinge => hingeKey(hinge) === this.selectedKey()));
    private readonly existingSignature = computed(() => JSON.stringify(this.existing()));
    protected readonly currentKey = computed(() => this.existing() ? this.selectedKey() : null);
    private readonly draft = linkedSignal({
        source: () => ({scope: this.scope(), key: this.currentKey(), signature: this.existingSignature()}),
        computation: () => {
            const choices = untracked(this.choices);
            const selection = untracked(this.snapshot)?.selection ?? [];
            const first = choices.find(choice => choice.body.entity === selection[0]) ?? choices[0];
            const other = choices.filter(choice => choice !== first);
            const second = other.find(choice => first?.body.settings.body_type === 'dynamic' ||
                choice.body.settings.body_type === 'dynamic') ?? other[0];
            return initialDraft(untracked(this.existing), first, second);
        },
    });
    protected readonly fields = form(this.draft);
    protected readonly vectors = vectors;
    protected readonly axes = axes;
    protected readonly motorFields = motorFields;
    protected readonly pending = signal(false);
    protected readonly canEdit = computed(() => this.editable() && this.snapshot()?.mode === 'edit' && !this.pending());
    protected readonly status = linkedSignal({source: this.scope, computation: (): string | null => null});
    protected readonly error = linkedSignal({source: this.scope, computation: (): string | null => null});
    private readonly candidate = computed((): {hinge: RigidBodyHinge | null; problem: string | null} => {
        const draft = this.draft();
        try {
            if (!draft.body1 || !draft.body2) throw new Error('Choose two rigid bodies.');
            const hinge = readHinge(draft, draft.body1, draft.body2, this.existing());
            this.validatePair(hinge, this.currentKey());
            return {hinge, problem: null};
        } catch (error) {
            return {hinge: null, problem: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly problem = computed(() => this.candidate().problem);
    protected readonly canApply = computed(() => {
        const candidate = this.candidate().hinge, existing = this.existing();
        return this.canEdit() && candidate !== null && (!existing || !sameHinge(existing, candidate));
    });
    protected readonly canMatchAnchors = computed(() => this.canEdit()
        && !!this.body(this.draft().body1) && !!this.body(this.draft().body2));

    protected selectHinge(value: string): void {
        if (this.pending()) return;
        this.selectedKey.set(value || null);
        this.status.set(null);
        this.error.set(null);
    }

    protected pickBody(slot: 'body1' | 'body2', value: EntityKey): void {
        if (!this.canEdit() || this.existing() || !this.body(value)) return;
        const other = slot === 'body1' ? 'body2' : 'body1';
        this.draft.update(draft => {
            const next = {...draft, [slot]: value, [other]: draft[other] === value ? null : draft[other]};
            return {...next, ...midpointAnchors(this.body(next.body1)?.entity, this.body(next.body2)?.entity)};
        });
        this.status.set(null);
        this.error.set(null);
    }

    protected matchAnchors(): void {
        if (!this.canMatchAnchors()) return;
        const draft = this.draft();
        const first = this.body(draft.body1)?.entity, second = this.body(draft.body2)?.entity;
        if (!first || !second) return;
        try {
            const anchor = readVector(draft.local_anchor1, 'Body A anchor', anchorLimit);
            const pivot = add(first.transform.position, rotate(anchor, first.transform.rotation));
            this.draft.set({...draft, local_anchor2: vectorDraft(toLocal(second, pivot))});
            this.error.set(null);
            this.status.set(null);
        } catch (error) {
            this.error.set(error instanceof Error ? error.message : String(error));
        }
    }

    protected async apply(): Promise<void> {
        const hinge = this.candidate().hinge;
        if (hinge && this.canApply()) await this.update(hinge);
    }

    protected async remove(): Promise<void> {
        if (this.canEdit() && this.currentKey()) await this.update(null);
    }

    private body(key: EntityKey | null): BodyChoice | undefined {
        return this.choices().find(choice => choice.body.entity === key);
    }

    private validatePair(hinge: RigidBodyHinge, editing: string | null): void {
        const first = this.body(hinge.body1), second = this.body(hinge.body2);
        if (!first || !second || first === second) throw new Error('Choose two different rigid bodies in this scene.');
        if (first.body.settings.body_type !== 'dynamic' && second.body.settings.body_type !== 'dynamic') {
            throw new Error('At least one hinge body must be Dynamic.');
        }
        const key = hingeKey(hinge);
        if (editing && key !== editing) throw new Error('Choose New Hinge to connect a different pair.');
        const hinges = this.hinges();
        if (key !== editing && hinges.some(other => hingeKey(other) === key)) {
            throw new Error('These bodies already share a hinge. Select it to edit.');
        }
        if (!editing && hinges.length >= hingeLimit) throw new Error('This scene already has 128 hinges.');
    }

    private async update(hinge: RigidBodyHinge | null): Promise<void> {
        const scope = this.scope(), key = this.currentKey(), signature = this.existingSignature();
        if (!scope) return;
        const selected = this.selectedKey();
        const current = () => !this.lifetime.destroyed && this.scope() === scope && this.selectedKey() === selected;
        this.pending.set(true);
        this.status.set(null);
        this.error.set(null);
        const apply = async () => {
            const snapshot = this.snapshot();
            if (!current() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (this.existingSignature() !== signature) throw new Error('The hinge changed. Review its settings again.');
            if (hinge) this.validatePair(hinge, key);
            const physics = this.physics();
            if (!physics) throw new Error('The current scene has no rigid bodies.');
            const existing = physics.hinges ?? [];
            const hinges = key ? existing.flatMap(entry => hingeKey(entry) === key ? (hinge ? [hinge] : []) : [entry])
                : [...existing, ...(hinge ? [hinge] : [])];
            const scenes: readonly RigidBodyScene[] = snapshot.project.rigid_body_scenes ?? [];
            await this.editor.execute({
                type: 'set_project',
                project: {...snapshot.project, rigid_body_scenes: scenes.map(scene =>
                    scene === physics ? {...scene, hinges} : scene)},
            }, scope.generation, snapshot.revision);
            if (current()) {
                this.selectedKey.set(hinge ? hingeKey(hinge) : null);
                this.status.set(hinge ? 'Hinge applied. Use Save All to keep it.' : 'Hinge removed.');
            }
        };
        try {
            if (this.editing) {
                const applied = await this.editing.withCommittedEdit(apply);
                if (!applied && current()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await apply();
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (!this.lifetime.destroyed) this.pending.set(false);
        }
    }
}
