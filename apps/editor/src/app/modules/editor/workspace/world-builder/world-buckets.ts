import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, inject, linkedSignal, signal} from '@angular/core';
import type {ModelMesh} from '../../../../core/editor/editor.models';
import {AssetThumbnail, AssetThumbnails} from '../assets-panel/asset-thumbnail';
import {WorldActions} from './world-actions';
import {WorldRange} from './world-range';
import {StarterThumb} from './starter-thumb';
import {WorldSession} from './world-session';
import {type BucketEntry, type Kind, bucketKinds, entry, isBuilding, remapMembership, title, uid} from './world-builder.models';

const starters = {
    grass: 'grass', trees: 'oak', ground: 'meadow', paths: 'dirt', walls: 'wall',
    rocks: 'rock', mountains: 'boulder', structures: 'crate', custom: 'crate',
};
export const starterTextures = ['meadow', 'dirt', 'sand', 'stone'];
const starterModels = ['oak', 'pine', 'grass', 'flowers', 'rock', 'boulder', 'wall', 'fence', 'gate', 'post', 'crate'];
const dragKind = 'application/x-game-engine-bucket-entry';

interface Choice {
    id: string;
    name: string;
    path?: string;
    meshes?: readonly ModelMesh[];
}

@Component({
    selector: 'editor-world-buckets',
    imports: [DecimalInput, AssetThumbnail, WorldRange, StarterThumb],
    providers: [AssetThumbnails],
    templateUrl: './world-buckets.html',
    styleUrls: ['./world-controls.scss', './world-buckets.scss'],
})
export class WorldBuckets {
    protected readonly state = inject(WorldSession);
    protected readonly actions = inject(WorldActions);
    protected readonly kinds = bucketKinds;
    protected readonly title = title;
    protected readonly isBuilding = isBuilding;
    protected readonly query = signal('');
    protected readonly isTexture = computed(() => ['ground', 'paths'].includes(this.state.bucket()?.kind));
    protected readonly choices = computed<Choice[]>(() => {
        const modelsToShow = this.state.bucket()?.kind === 'structures' ? ['cottage','workshop', ...starterModels] : starterModels;
        const basic = (this.isTexture() ? starterTextures : modelsToShow)
            .map(asset => ({id: 'starter:' + asset, name: title(asset) + ' · Starter'}));
        const editor = this.state.editor;
        if (this.isTexture()) return [...basic, ...editor.catalogueFiles().filter(file => file.kind === 'texture' && file.asset_id)
            .map(file => ({id: file.asset_id!, name: file.name, path: file.path}))];
        const models = (editor.modelAssets() ?? []).filter(file => (!file.kind || ['model', 'prefab'].includes(file.kind)) && file.asset_id)
            .map(file => ({id: file.asset_id!, name: file.name, path: file.path, meshes: file.meshes}));
        const layouts = this.actions.layouts().filter(file => file.steps?.includes('map'))
            .map(file => ({id: 'layout:' + file.id, name: file.name + ' · Layout'}));
        return [...basic, ...models, ...layouts];
    });
    protected readonly kindsById = computed(() => new Map(this.choices().map(item => [item.id, item])));
    protected readonly filtered = computed(() => {
        const term = this.query().toLowerCase().trim();
        return this.choices().filter(choice => (choice.name + ' ' + (choice.path ?? '')).toLowerCase().includes(term)).slice(0, 48);
    });
    protected readonly replace = linkedSignal(() => { this.state.bucket()?.id; return ''; });
    protected readonly total = computed(() => this.state.bucket()?.entries.reduce((n, e) => n + e.weight, 0) ?? 0);
    protected readonly used = computed(() => {
        const id = this.state.bucket()?.id;
        const world = this.state.recipe();
        return world.layers.some(layer => layer.bucket === id) ||
            world.drawings.some(d => d.bucket === id || d.border === id || d.points.some(p => p.bucket === id));
    });

    protected create(kind: Kind): void {
        this.state.newBucket(kind, 'starter:' + starters[kind]);
    }
    protected copy(): void {
        const bucket = this.state.bucket();
        this.state.putBucket({...bucket, id: uid(), name: bucket.name + ' copy'});
    }
    protected remove(): void {
        if (this.used()) return;
        const bucket = this.state.bucket();
        this.state.change({buckets: this.state.recipe().buckets.filter(item => item !== bucket)});
        this.state.paint.set('');
        this.state.bucketId.set('');
    }
    protected update(item: BucketEntry, patch: Partial<BucketEntry>): void {
        this.state.patchBucket({entries: remapMembership(this.state.bucket().entries, item.id, patch)});
    }
    protected floors(item: BucketEntry, value: number): void {
        const stairs = value === 2 ? {length: Math.max(6, item.length), depth: Math.max(8, item.depth ?? 4)} : {};
        this.update(item, {floors: value, ...stairs});
    }
    protected removeEntry(item: BucketEntry): void {
        this.state.patchBucket({entries: this.state.bucket().entries.filter(e => e !== item)});
        this.replace.set('');
    }
    protected add(asset: string): void {
        const bucket = this.state.bucket();
        const target = bucket.entries.find(e => e.id === this.replace());
        const choice = this.kindsById().get(asset);
        if (!choice) return;
        const mesh = choice.meshes?.[0]?.id ?? null;
        if (target) {
            const building = isBuilding(asset);
            this.update(target, {asset, mesh,
                ...(building && !isBuilding(target.asset) ? {length: 6, scale: [1,1] as [number, number]} : {}),
                ...(!building && isBuilding(target.asset) ? {depth: undefined, floors: undefined} : {})});
        }
        else if (bucket.entries.length < 8) this.state.patchBucket({entries: [...bucket.entries, {...entry(asset, bucket.kind), mesh}]});
        this.replace.set('');
    }
    protected drag(event: DragEvent, id: string): void {
        event.dataTransfer?.setData(dragKind, id);
    }
    protected over(event: DragEvent): void {
        if (event.dataTransfer?.types.includes(dragKind)) event.preventDefault();
    }
    protected drop(event: DragEvent): void {
        event.preventDefault();
        if (!this.actions.busy() && !this.state.isProposal()) this.add(event.dataTransfer?.getData(dragKind) ?? '');
    }
}
