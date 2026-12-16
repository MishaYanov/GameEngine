import {DecimalInput} from '../../../../shared/decimal-input';
import {ActionError} from '../../components/action-error/action-error';
import {Component, computed, effect, inject, input, output, signal, untracked} from '@angular/core';
import {type BuilderDraft} from '../game-builder/game-builder.models';
import {WorldActions} from './world-actions';
import {WorldSession, type Page} from './world-session';
import {DrawingCanvas} from './drawing-canvas';
import {WorldInspector} from './world-inspector';
import {WorldBuckets} from './world-buckets';
import {WorldLibrary} from './world-library';
import {WorldReviewPanel} from './world-review';
import {type WorldStarter, type Bounds, type Drawing, type Layer, tools, title, palette} from './world-builder.models';

@Component({
    selector: 'editor-world-builder',
    providers: [WorldSession, WorldActions],
    imports: [ActionError, DecimalInput, DrawingCanvas, WorldInspector, WorldBuckets, WorldLibrary, WorldReviewPanel],
    templateUrl: './world-builder.html',
    styleUrls: ['./world-controls.scss', './world-builder.scss'],
    host: {'data-editor-shortcut-scope': 'workspace', '(keydown)': 'key($event)'},
})
export class WorldBuilder {
    readonly sketch = input<BuilderDraft | null>(null);
    readonly proposal = input(false);
    readonly starter = input<WorldStarter>();
    readonly closed = output<void>();
    readonly playRequested = output<void>();
    readonly gameRequested = output<BuilderDraft['spawn'] | null>();
    protected readonly state = inject(WorldSession);
    protected readonly actions = inject(WorldActions);
    readonly viewing = this.actions.viewing;
    protected readonly pages: Page[] = ['World', 'Buckets', 'Inspector', 'Library', 'Review'];
    protected readonly tools = tools;
    protected readonly title = title;
    protected readonly palette = palette;
    protected readonly boundLabels = ['Min X', 'Min Z', 'Max X', 'Max Z'];
    protected readonly showOutline = signal(false);
    protected readonly locked = computed(() => this.actions.busy() || this.state.isProposal() || this.viewing());
    protected readonly sceneTitle = computed(() => {
        const snap = this.state.editor.snapshot();
        return snap?.scenes.find(scene => scene.id === snap.active_scene_id)?.asset_path.split('/').at(-1)
            ?.replace(/\.json$/i, '') ?? snap?.active_scene_id;
    });
    protected readonly layers = computed(() => {
        const world = this.state.recipe();
        const grouped = new Map<string, Drawing[]>();
        for (const drawing of world.drawings) {
            const items = grouped.get(drawing.layer) ?? [];
            items.push(drawing);
            grouped.set(drawing.layer, items);
        }
        return world.layers.map(layer => ({layer, shapes: grouped.get(layer.id) ?? []}));
    });

    constructor() {
        let previous: string | undefined;
        effect(() => {
            const scene = this.state.scene();
            const starter = this.starter();
            const sketch = this.sketch();
            const proposal = this.proposal();
            untracked(() => {
                this.actions.cancel();
                this.actions.resetReview();
                this.state.status.set(null);
                this.state.resetSelection();
                // A scene change should not replay a starter intended for the previous scene.
                if (previous !== undefined && previous !== scene) void this.actions.refresh();
                else void this.actions.refresh(sketch, proposal, starter);
                previous = scene;
            });
        });
    }

    protected key(event: KeyboardEvent): void {
        if (this.locked() || !(event.ctrlKey || event.metaKey) || !['z', 'y'].includes(event.key.toLowerCase())
            || (event.target as Element)?.closest('input,textarea,select,[contenteditable]')) return;
        event.preventDefault();
        event.stopPropagation();
        this.state.historyStep(event.shiftKey || event.key.toLowerCase() === 'y');
    }
    protected configureGame(): void {
        const world = this.state.status()?.current;
        if (!world) return;
        const spawn = world.drawings.find(d => d.id.startsWith('spawn-'))?.points[0];
        const [x, z, x1, z1] = world.bounds;
        this.gameRequested.emit(spawn ? [spawn.x, 0, spawn.z] : world.drawings.some(d => d.id === 'perimeter')
            ? [-8, 0, 0] : [(x + x1) / 2, 0, (z + z1) / 2]);
    }
    protected changeBound(index: number, value: number): void {
        const bounds: Bounds = [...this.state.recipe().bounds];
        bounds[index] = value;
        this.state.change({bounds});
    }
    protected selectLayer(layer: Layer): void {
        this.state.useTool('select');
        this.state.selectLayer(layer);
        this.showOutline.set(false);
    }
    protected selectDrawing(drawing: Drawing): void {
        this.state.useTool('select');
        this.state.selectDrawing(drawing);
        this.showOutline.set(false);
    }
    protected visible(layer: Layer): void {
        this.state.change({layers: this.state.recipe().layers.map(l => l === layer ? {...l, enabled: !l.enabled} : l)});
    }
    protected async reroll(): Promise<void> {
        this.state.reroll();
        await this.actions.preview();
    }
}
