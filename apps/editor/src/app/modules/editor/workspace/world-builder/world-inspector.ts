import {DecimalInput} from '../../../../shared/decimal-input';
import {Component, computed, inject} from '@angular/core';
import {WorldSession} from './world-session';
import {WorldRange} from './world-range';
import {type ControlPoint, type Drawing, type Position, point, title} from './world-builder.models';
import {starterTextures} from './world-buckets';
import {buildLot, type LotOptions} from './settlement';
import {WorldActions} from './world-actions';

@Component({
    selector: 'editor-world-inspector',
    imports: [DecimalInput, WorldRange],
    templateUrl: './world-inspector.html',
    styleUrl: './world-controls.scss',
})
export class WorldInspector {
    private readonly actions = inject(WorldActions);
    protected readonly state = inject(WorldSession);
    protected readonly title = title;
    protected readonly axes = ['X', 'Y', 'Z'];
    protected readonly layerDrawings = computed(() => this.state.recipe().drawings.filter(d => d.layer === this.state.layer()?.id));
    protected readonly canReroll = computed(() => this.layerDrawings().some(d => d.kind !== 'erase'));
    protected readonly groundDrawings = computed(() => {
        const layer = this.state.layer();
        return this.layerDrawings().filter(d => d.kind !== 'erase' &&
            this.state.byId(d.bucket || layer.bucket)?.kind === 'ground');
    });
    protected blend(value: number): void {
        if (!(value >= .01 && value <= 128)) {
            this.state.error.set('Choose a blend distance from 0.01 to 128 metres.');
            return;
        }
        const ground = new Set(this.groundDrawings());
        this.state.change({drawings:this.state.recipe().drawings.map(d => ground.has(d) ? {...d,falloff:value,transition:0} : d)});
        this.actions.live.set(true);
    }
    protected road(value: string): void {
        const drawing = this.state.drawing();
        if (!drawing || !['','bridge','street','river'].includes(value)) return;
        const width = value ? Math.max(2,Math.min(8,drawing.width)) : drawing.width;
        const recipe = this.state.recipe();
        if (value === 'river' && (!recipe.terrain || recipe.grid > 4)) {
            this.state.error.set('Enable terrain and set grid spacing to 4 m or less before drawing a river.');
            return;
        }
        const channel = value === 'river' ? {width: Math.max(width, recipe.grid * 2), height: .8} : {};
        this.state.patchDrawing({road: value as Drawing['road'], width, ...channel});
        this.actions.live.set(true);
    }
    protected readonly layerIndex = computed(() => this.state.recipe().layers.indexOf(this.state.layer()));
    protected readonly segmentBucket = computed(() => this.state.byId(this.state.segment()?.bucket || this.state.drawing()?.border || this.state.fill()?.id || ''));
    protected readonly sources = computed(() => [
        ...starterTextures.map(item => ({id: 'starter:' + item, name: title(item)})),
        ...this.state.editor.catalogueFiles().filter(file => file.kind === 'texture' && file.asset_id)
            .map(file => ({id: file.asset_id!, name: file.name})),
    ]);
    protected readonly names = computed(() => new Map([
        ...this.state.editor.modelAssets()?.map(model => [model.asset_id, model.name] as const) ?? [],
        ...this.sources().map(file => [file.id, file.name] as const),
    ]));
    protected readonly numbers = [
        {key: 'width', label: 'Width (m)', min: .25, max: 40},
        {key: 'shoulder', label: 'Shoulder (m)', min: 0, max: 100},
        {key: 'density', label: 'Density per m²', min: 0, max: 16},
        {key: 'spacing', label: 'Spacing (m)', min: 0, max: 128},
        {key: 'cluster', label: 'Patch size (m)', min: 0, max: 128},
        {key: 'height', label: 'Height (m)', min: -1000, max: 1000},
        {key: 'falloff', label: 'Falloff', min: .01, max: 128},
        {key: 'roughness', label: 'Roughness', min: 0, max: 1},
    ] as const;
    protected readonly fields = computed(() => {
        const drawing = this.state.drawing();
        if (!drawing) return [];
        const kind = this.state.fill()?.kind;
        const path = kind === 'paths' || this.state.byId(drawing.border)?.kind === 'paths';
        const mountain = kind === 'mountains';
        return this.numbers.filter(({key}) => {
            if (drawing.kind === 'erase') return key === 'width';
            switch (key) {
                case 'width': return path || mountain || ['brush','line','point'].includes(drawing.kind);
                case 'shoulder': return path;
                case 'roughness': case 'height': return mountain;
                case 'falloff': return mountain || (kind === 'ground' && !drawing.transition) || path;
                case 'cluster': return mountain || kind === 'grass' || kind === 'ground';
                case 'spacing': return kind !== 'ground' && kind !== 'paths';
                case 'density': return !['ground','walls','paths'].includes(kind ?? '') && drawing.kind !== 'point';
            }
        });
    });

    protected name(id: string): string {
        return this.names().get(id) ?? title(id.replace(/^starter:/, ''));
    }
    protected bound(key: string, value: number): void { this.state.patchDrawing({[key]: value}); }
    protected select(id: string): void { this.state.selectDrawing(this.layerDrawings().find(item => item.id === id)); }
    protected removeLayer(): void {
        const layer = this.state.layer();
        if (!layer || this.layerDrawings().length) return;
        this.state.change({layers: this.state.recipe().layers.filter(item => item !== layer)});
        this.state.resetSelection();
    }
    protected beginHole(): void { this.state.useTool('area'); this.state.hole.set(true); }
    protected rerollLayer(): void {
        this.state.rerollLayer();
        this.actions.live.set(true);
    }
    protected develop(area: Drawing, style: 'cottage' | 'workshop' | 'village', options: LotOptions): void {
        try {
            const change = buildLot(this.state.recipe(), area, style, options);
            this.state.change(change);
            this.state.useTool('select');
            this.state.selectDrawing(this.state.drawing());
            this.actions.live.set(true);
            this.state.notice.set('Live preview enabled. Edit the new bucket in Buckets or undo the conversion.');
            this.state.bucketId.set(this.state.drawing()?.bucket ?? '');
        } catch (error) {
            this.state.error.set(error instanceof Error ? error.message : String(error));
        }
    }
    protected segment(p: ControlPoint): void {
        this.state.selected.set(null);
        this.state.segmentId.set(p.id === this.state.segmentId() ? '' : p.id);
    }
    protected pinAxis(index: number, value: number): void {
        const item = this.state.selected();
        if (!item) return;
        const position: Position = [...(this.state.pin()?.position ?? item.position)];
        position[index] = value;
        this.state.pinPlacement(item, {position, entry: this.state.pin()?.entry || item.entry});
    }
    protected removePoint(d: Drawing, p: ControlPoint): void {
        this.state.patchDrawing({points: d.points.filter(item => item !== p)});
        this.state.segmentId.set('');
    }
    protected split(d: Drawing, p: ControlPoint): void {
        const at = d.points.indexOf(p);
        const next = d.points[at + 1] ?? d.points[0];
        const points = d.points.slice();
        const middle = point((p.x + next.x) / 2, (p.z + next.z) / 2);
        points.splice(at + 1, 0, {...middle, bucket: p.bucket, asset: p.asset});
        this.state.patchDrawing({points});
        this.state.segmentId.set(middle.id);
    }
    protected removeHole(drawing: Drawing, index: number): void {
        this.state.patchDrawing({holes: drawing.holes.filter((_, i) => i !== index)});
    }
}
