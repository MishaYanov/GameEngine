import {Service, signal} from '@angular/core';

export const profiles = [
    {id:'fps', name:'First-person (FPS)', hint:'Eye-level camera, keyboard movement and an enclosed room.'},
    {id:'adventure', name:'Third-person adventure', hint:'Orbit camera, visible character and a courtyard with a key and door.'},
    {id:'survival', name:'Survival', hint:'Collect supplies on a simple platform or draw a forest before placing the player.'},
    {id:'platformer', name:'3D platformer', hint:'Raised obstacles, stronger jumps, a follow camera and a finish pickup.'},
    {id:'top_down', name:'Top-down RPG', hint:'Orthographic camera, visible character and a companion that follows you.'},
] as const;
export type GameProfile = typeof profiles[number]['id'];

/** A one-time handoff scoped to a newly created workspace, never a reopened project. */
@Service()
export class ProjectStart {
    readonly pending = signal<{generation: number; profile: GameProfile} | null>(null);
}
