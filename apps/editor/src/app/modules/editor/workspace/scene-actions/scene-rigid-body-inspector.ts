import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {Component, computed, DestroyRef, inject, input, linkedSignal, signal, untracked} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {parseF32} from '../../../../core/editor/authoring-number';
import type {EditorSnapshot, EntityKey, SceneEntity, SceneId} from '../../../../core/editor/editor.models';
import {EditorService} from '../../../../core/editor/editor.service';
import {
    isRigidBodyType, type RigidBodyNumber, type RigidBodyScene, type RigidBodySettings, rigidBodyDefaults,
    rigidBodyRanges, type RigidBodyType, validRigidBodyNumber,
} from '../../../../core/editor/rigid-body.models';
import {SceneEditingService} from '../scene-editing.service';

interface Target {
    readonly generation: number;
    readonly scene: SceneId;
    readonly key: EntityKey;
}

type BodyDraft = Record<RigidBodyNumber, string> & {body_type: RigidBodyType; continuous_collision: boolean};

const numericFields: readonly {key: RigidBodyNumber; label: string}[] = [
    {key: 'mass', label: 'Mass (kg)'},
    {key: 'gravity_scale', label: 'Gravity scale'},
    {key: 'friction', label: 'Friction'},
    {key: 'restitution', label: 'Restitution'},
    {key: 'linear_damping', label: 'Linear damping'},
    {key: 'angular_damping', label: 'Angular damping'},
];

function selectedEntity(snapshot: EditorSnapshot | null | undefined): SceneEntity | undefined {
    return snapshot?.selection.length === 1
        ? snapshot.document.entities.find(entity => entity.key === snapshot.selection[0])
        : undefined;
}

function bodyEligibility(entity: SceneEntity | undefined, projectRate: number, kind: RigidBodyType): string | null {
    if (projectRate < 30) return 'Set the project simulation rate to at least 30 Hz.';
    if (!entity) return 'Select one scene object.';
    if (entity.parent != null || entity.active === false || entity.linked_prefab || entity.character_controller ||
        entity.terrain_tile || entity.water_surface) {
        return 'Rigid bodies require an active scene root with its own transform and collider.';
    }
    const collider = entity.collider;
    if (!collider || entity.collision_enabled === false || collider.interaction?.sensor) {
        return 'Enable a solid collider on the selected object.';
    }
    if (collider.kind === 'oriented_box' || collider.kind === 'sphere' || collider.kind === 'convex_hull') return null;
    if (collider.kind === 'compound') {
        const [x, y, z] = entity.transform.scale;
        const rotated = collider.parts.some(part => part.kind === 'oriented_box' && part.rotation.some(axis => axis !== 0));
        return rotated && (x <= 0 || x !== y || x !== z)
            ? 'Rotated compound colliders require a positive uniform object scale.' : null;
    }
    if (collider.kind === 'static_tri_mesh') {
        return kind === 'fixed' ? null : 'A static triangle mesh supports Fixed bodies only.';
    }
    if (collider.kind === 'box' && entity.transform.rotation.every(axis => axis === 0)) {
        return kind === 'fixed' ? null : 'An axis-aligned Box supports Fixed bodies only. Use an Oriented Box for a moving body.';
    }
    return 'Use an Oriented Box, Sphere, Compound, or Convex Hull collider.';
}

function attachedHinge(scene: RigidBodyScene | undefined, key: EntityKey): boolean {
    return scene?.hinges?.some(hinge => hinge.body1 === key || hinge.body2 === key) ?? false;
}

function initialDraft(settings: RigidBodySettings, kind: RigidBodyType): BodyDraft {
    return {
        body_type: kind,
        mass: String(settings.mass),
        gravity_scale: String(settings.gravity_scale),
        friction: String(settings.friction),
        restitution: String(settings.restitution),
        linear_damping: String(settings.linear_damping),
        angular_damping: String(settings.angular_damping),
        continuous_collision: settings.continuous_collision,
    };
}

function updatePhysics(
    scenes: readonly RigidBodyScene[], target: Target, settings: RigidBodySettings | null,
): readonly RigidBodyScene[] {
    const scene = scenes.find(entry => entry.scene_id === target.scene);
    const replacement = settings ? {entity: target.key, settings} : null;
    if (!scene) return replacement ? [...scenes, {scene_id: target.scene, gravity: [0, -9.81, 0], bodies: [replacement]}] : scenes;
    const bodies = scene.bodies.flatMap(body => body.entity === target.key ? (replacement ? [replacement] : []) : [body]);
    if (replacement && !scene.bodies.some(body => body.entity === target.key)) bodies.push(replacement);
    if (bodies.length === 0) return scenes.filter(entry => entry !== scene);
    return scenes.map(entry => entry === scene ? {...scene, bodies} : entry);
}

@Component({
    selector: 'editor-scene-rigid-body-inspector',
    imports: [DecimalField, DecimalValidation, FormField],
    template: `
        @if (supported()) {
            <details class="rigid-bodies">
                <summary>Rigid Bodies</summary>
                @if (entity(); as selected) {
                    <p>{{ selected.name || selected.key }}</p>
                    <fieldset [decimalValid]="!problem()" [disabled]="!editable() || pending()">
                        <legend>{{ currentBody() ? 'Rigid body settings' : 'Add a rigid body' }}</legend>
                        <label>Body type
                            <select [formField]="fields.body_type">
                                <option value="dynamic">Dynamic</option>
                                <option value="kinematic">Kinematic</option>
                                <option value="fixed">Fixed</option>
                            </select>
                        </label>
                        @for (field of numbers; track field.key) {
                            <label>{{ field.label }}
                                <input inputmode="decimal" [formField]="fields[field.key]"/>
                            </label>
                        }
                        <label class="checkbox">
                            <input type="checkbox" [formField]="fields.continuous_collision"/>
                            Continuous collision for Dynamic bodies
                        </label>
                    </fieldset>
                    @if (problem(); as feedback) { <p role="status">{{ feedback }}</p> }
                    <div class="actions">
                        <button type="button" [disabled]="!canApply()" (click)="apply()">
                            {{ currentBody() ? 'Apply Rigid Body' : 'Add Rigid Body' }}
                        </button>
                        @if (currentBody()) {
                            <button type="button" [disabled]="!editable() || pending() || hinged()" (click)="remove()">
                                Remove Rigid Body
                            </button>
                        }
                    </div>
                    @if (hinged()) { <p role="status">This body is used by a hinge and cannot be removed here.</p> }
                } @else {
                    <p>Select one scene object in the Hierarchy to configure a rigid body.</p>
                }
                @if (status(); as feedback) { <p role="status">{{ feedback }}</p> }
                @if (error(); as failure) { <p role="alert">{{ failure }}</p> }
            </details>
        }
    `,
    styles: [`
        :host {display: block; min-inline-size: 0}
        :host(:empty) {display: none}
        summary {cursor: var(--cursor-action)}
        fieldset {display: grid; grid-template-columns: repeat(auto-fit, minmax(min(11rem, 100%), 1fr));
            gap: var(--space-2); min-inline-size: 0; margin: var(--space-2) 0; padding: var(--space-2)}
        label {display: grid; min-inline-size: 0; gap: var(--space-1)}
        .checkbox, .actions {display: flex; align-items: center; flex-wrap: wrap; gap: var(--space-2)}
        .checkbox {grid-column: 1 / -1}
        p {margin: var(--space-2) 0; overflow-wrap: anywhere}
    `],
})
export class SceneRigidBodyInspector {
    readonly editable = input(false);

    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly lifetime = inject(DestroyRef);
    private readonly snapshot = this.editor.snapshot;
    protected readonly supported = computed(() => this.editor.capabilities()?.commands?.some(
        command => command.name === 'set_project',
    ) ?? false);
    protected readonly entity = computed(() => selectedEntity(this.snapshot()));
    private readonly target = computed<Target | null>(() => {
        const scene = this.snapshot()?.active_scene_id, key = this.entity()?.key;
        return scene !== undefined && key !== undefined ? {scene, key, generation: this.editor.workspaceGeneration()} : null;
    }, {equal: (a, b) => a?.generation === b?.generation && a?.scene === b?.scene && a?.key === b?.key});
    private readonly physics = computed(() => {
        const target = this.target();
        return this.snapshot()?.project.rigid_body_scenes?.find(scene => scene.scene_id === target?.scene);
    });
    protected readonly currentBody = computed(() => {
        const target = this.target();
        return this.physics()?.bodies.find(body => body.entity === target?.key);
    });
    private readonly bodySignature = computed(() => JSON.stringify(this.currentBody()?.settings));
    protected readonly hinged = computed(() => {
        const target = this.target();
        return !!target && attachedHinge(this.physics(), target.key);
    });
    private readonly defaultKind = computed<RigidBodyType>(() => {
        const collider = this.entity()?.collider;
        return collider?.kind === 'box' || collider?.kind === 'static_tri_mesh' ? 'fixed' : 'dynamic';
    });
    private readonly draft = linkedSignal({
        source: () => ({target: this.target(), signature: this.bodySignature(), defaultKind: this.defaultKind()}),
        computation: ({defaultKind}) => {
            const settings = untracked(this.currentBody)?.settings;
            return initialDraft(settings ?? rigidBodyDefaults, settings?.body_type ?? defaultKind);
        },
    });
    protected readonly fields = form(this.draft);
    protected readonly numbers = numericFields;
    protected readonly pending = signal(false);
    protected readonly status = linkedSignal({source: this.target, computation: (): string | null => null});
    protected readonly error = linkedSignal({source: this.target, computation: (): string | null => null});
    private readonly candidate = computed(() => {
        const draft = this.draft();
        const settings = {...(this.currentBody()?.settings ?? rigidBodyDefaults),
            body_type: draft.body_type, continuous_collision: draft.continuous_collision};
        if (!isRigidBodyType(draft.body_type)) return {settings: null, error: 'Choose a supported body type.'};
        for (const {key, label} of numericFields) {
            const value = parseF32(draft[key]);
            if (!validRigidBodyNumber(key, value)) {
                const [min, max] = rigidBodyRanges[key];
                return {settings: null, error: label + ' must be between ' + min + ' and ' + max + '.'};
            }
            settings[key] = value;
        }
        return {settings, error: null};
    });
    protected readonly problem = computed(() => bodyEligibility(
        this.entity(), this.snapshot()?.project.fixed_hz ?? 0, this.draft().body_type,
    ) ?? this.candidate().error);
    protected readonly canApply = computed(() => {
        const proposed = this.candidate().settings, existing = this.currentBody()?.settings;
        return this.editable() && !this.pending() && !this.problem() && proposed !== null &&
            (!existing || existing.body_type !== proposed.body_type || existing.continuous_collision !== proposed.continuous_collision ||
                numericFields.some(({key}) => Math.fround(existing[key]) !== Math.fround(proposed[key])));
    });

    protected async apply(): Promise<void> {
        const settings = this.candidate().settings;
        if (settings && this.canApply()) await this.update(settings);
    }

    protected async remove(): Promise<void> {
        if (this.editable() && !this.pending() && this.currentBody() && !this.hinged()) await this.update(null);
    }

    private async update(settings: RigidBodySettings | null): Promise<void> {
        const target = this.target(), signature = this.bodySignature();
        if (!target) return;
        const current = () => !this.lifetime.destroyed && this.target() === target;
        this.pending.set(true);
        this.status.set(null);
        this.error.set(null);
        const apply = async () => {
            const snapshot = this.snapshot();
            if (!current() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (this.bodySignature() !== signature) throw new Error('The rigid body changed. Review its settings again.');
            const scenes = snapshot.project.rigid_body_scenes ?? [];
            const scene = scenes.find(entry => entry.scene_id === target.scene);
            if (!settings && attachedHinge(scene, target.key)) {
                throw new Error('This body is used by a hinge and cannot be removed here.');
            }
            if (settings) {
                const problem = bodyEligibility(selectedEntity(snapshot), snapshot.project.fixed_hz, settings.body_type);
                if (problem) throw new Error(problem);
            }
            await this.editor.execute({
                type: 'set_project', project: {...snapshot.project, rigid_body_scenes: updatePhysics(scenes, target, settings)},
            }, target.generation, snapshot.revision);
            if (current()) this.status.set(settings ? 'Rigid body applied. Use Save All to keep it.' : 'Rigid body removed.');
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
