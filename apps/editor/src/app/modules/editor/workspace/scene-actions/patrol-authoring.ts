import {Component, computed, input, linkedSignal, output} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {parseF32} from '../../../../core/editor/authoring-number';
import type {SceneEntity} from '../../../../core/editor/editor.models';
import {type SceneNavigation, type SceneNavigationFollower, validSceneNavigation} from '../../../../core/editor/npc-navigation.models';
import {EditorSearchPicker} from '../../../../shared/components/search-picker/search-picker';
import {EncounterPresets} from '../components/encounter-presets';

/** Filter the authoring choices. The native navigation bake still validates the complete body and route. */
export function patrolActor(object: SceneEntity): boolean {
    const motor = object.character_controller;
    const box = object.collider;
    if (!motor?.enabled || motor.settings.walk_speed <= 0 || object.active === false ||
        object.parent != null || object.collision_enabled === false || box?.kind !== 'box' || box.interaction?.sensor ||
        object.transform.rotation.some(axis => Math.abs(axis) > 1e-6) ||
        object.transform.scale.some(axis => Math.abs(axis - 1) > 1e-6)) return false;
    const radius = Math.max(box.half_extents[0], box.half_extents[2]) + 0.001;
    const height = box.half_extents[1] * 2;
    return radius >= 0.01 && radius <= 16 && height >= 0.05 && height <= 32 &&
        motor.settings.ground_probe < Math.min(...box.half_extents) && motor.settings.step_height < height;
}

function settings(follower?: SceneNavigationFollower) {
    return {
        arrival: String(follower?.arrival_radius ?? 0.15),
        wait: String(follower?.patrol?.wait_seconds ?? 1),
        pause: String(follower?.patrol?.pause_distance ?? 0),
    };
}

function option({key, name}: SceneEntity) {
    return {id: key, label: name, description: key};
}

@Component({
    selector: 'editor-patrol-authoring',
    imports: [FormField, EditorSearchPicker, EncounterPresets],
    templateUrl: './patrol-authoring.html',
    styleUrl: './patrol-authoring.scss',
})
export class PatrolAuthoring {
    readonly navigation = input.required<SceneNavigation>();
    readonly entities = input.required<readonly SceneEntity[]>();
    readonly disabled = input(false);
    readonly changed = output<SceneNavigation>();
    protected readonly followers = computed(() => this.navigation().followers ?? []);
    protected readonly actors = computed(() => this.entities().filter(patrolActor).map(option));
    protected readonly actor = linkedSignal({source: this.navigation, computation: () => ''});
    protected readonly existing = computed(() => this.followers().find(item => item.actor === this.actor()));
    protected readonly destination = linkedSignal(() => this.existing()?.destination ?? '');
    protected readonly destinations = computed(() => this.entities().filter(item =>
        item.key !== this.actor() && item.active !== false).map(option));
    protected readonly values = linkedSignal(() => settings(this.existing()));
    protected readonly fields = form(this.values);
    protected readonly local = computed(() => {
        const control = this.entities().find(item => item.key === this.actor())?.player_controller;
        return control?.enabled && control.settings.local;
    });
    protected readonly review = computed(() => {
        const actor = this.actor();
        const destination = this.destination();
        const {arrival, wait, pause} = this.values();
        const arrival_radius = parseF32(arrival);
        const wait_seconds = parseF32(wait);
        const pause_distance = parseF32(pause);
        if (!this.actors().some(item => item.id === actor)) return 'Choose a mobile actor with an upright root box and an enabled Character Controller.';
        if (!this.destinations().some(item => item.id === destination)) return 'Choose a different active destination object near the floor.';
        if (arrival_radius === null || arrival_radius < 0.03 || arrival_radius > 2) return 'Use an arrival radius of 0.03 to 2 metres.';
        if (wait_seconds === null || wait_seconds < 0 || wait_seconds > 60) return 'Wait time must be from 0 to 60 seconds.';
        if (pause_distance === null || pause_distance < 0 || pause_distance > 50) return 'Pause distance must be from 0 to 50 metres.';
        const next = {actor, destination, arrival_radius, patrol: {wait_seconds, pause_distance}};
        const followers = this.existing() ? this.followers().map(item => item.actor === actor ? next : item)
            : [...this.followers(), next];
        const navigation = {...this.navigation(), followers};
        return validSceneNavigation(navigation) ? navigation : 'Use at most 16 followers and 256 gates in a follower scene.';
    });
    protected readonly problem = computed(() => {
        const review = this.review();
        return typeof review === 'string' ? review : '';
    });

    protected copyTiming(follower: SceneNavigationFollower): void {
        this.values.set(settings(follower));
    }

    protected remove(actor: string): void {
        if (this.disabled()) return;
        this.changed.emit({...this.navigation(), followers: this.followers().filter(item => item.actor !== actor)});
    }

    protected stage(): void {
        const review = this.review();
        if (!this.disabled() && typeof review !== 'string') this.changed.emit(review);
    }
}
