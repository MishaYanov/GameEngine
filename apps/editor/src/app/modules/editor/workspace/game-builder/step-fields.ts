import {Component, computed, inject, input, output} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import {DecimalInput} from '../../../../shared/decimal-input';
import {DEFAULT_GAME_INPUT, GAME_KEYS, MOVEMENT_AXES, type MovementAxis} from '../../../../core/game-input/game-input.models';
import {presets, type BuilderDraft, type BuilderTool, type Point, type Preset, type Step} from './game-builder.models';
import {resizeGrid, SketchGrid} from './sketch-grid';

type Numeric = {[K in keyof BuilderDraft]: BuilderDraft[K] extends number ? K : never}[keyof BuilderDraft];
type Field = readonly [Numeric, string, number];
const fields: Partial<Record<Step, Field[]>> = {
    player: [
        ['walk_speed', 'Walk speed (m/s)', .1], ['acceleration', 'Acceleration (m/s²)', 1],
        ['gravity', 'Gravity (m/s²)', 1], ['jump_speed', 'Jump speed (m/s)', .1],
    ],
    camera: [
        ['fov_degrees', 'Field of view (°)', 1], ['eye_height', 'Eye height (m)', .01],
        ['smoothing', 'Step smoothing (s)', .01], ['bob', 'Head bob (m)', .01],
    ],
    spawn: [['yaw_degrees', 'Facing (°)', 5]],
    npc: [['npc_speed', 'Walk speed (m/s)', .1],['npc_arrival','Stopping distance (m)',.05]],
};

@Component({
    selector: 'editor-builder-step',
    imports: [DecimalInput, SketchGrid],
    templateUrl: './step-fields.html',
    styleUrls: ['./builder-fields.scss', './step-fields.scss'],
})
export class StepFields {
    readonly draft = input.required<BuilderDraft>();
    readonly step = input.required<Step>();
    readonly canOpen = input<(tool: BuilderTool) => boolean>(() => true);
    readonly inputActionsAvailable = input(false);
    readonly inputRequested = output<'add' | 'edit'>();
    readonly changed = output<Partial<BuilderDraft>>();
    readonly toolRequested = output<BuilderTool>();
    readonly captureRequested = output<void>();
    protected readonly editor = inject(EditorService);
    protected readonly presets = Object.entries(presets);
    protected readonly keys = GAME_KEYS;
    protected readonly movementAxes = MOVEMENT_AXES;
    protected readonly axes = ['X', 'Y', 'Z'];
    protected readonly positions = {npc_start: 'NPC start', npc_destination: 'Destination',
        key_position: 'Key position', door_position: 'Door position', supply_position: 'Supply position'};
    protected readonly locations = computed<(keyof typeof this.positions)[]>(() => {
        if (this.step() === 'supplies') return ['supply_position'];
        if (this.step() !== 'npc') return ['key_position', 'door_position'];
        return this.draft().npc_companion ? ['npc_start'] : ['npc_start', 'npc_destination'];
    });
    protected readonly characters = computed(() => this.editor.document()?.entities.filter(e =>
        e.active && e.character_controller?.enabled && e.animation?.settings.source.character) ?? []);
    protected readonly clipNames = computed(() => this.characters()
        .find(e => e.key === this.draft().animation_target)?.animation?.settings.source.character?.clips ?? []);
    protected readonly clipRoles = ['Idle','Walk','Air'];
    protected readonly externalCamera = computed(() => !['fps','survival'].includes(this.draft().profile));
    protected setClip(index:number, clip:number):void {
        const clips: [number,number,number] = [...this.draft().animation_clips];
        clips[index]=clip;
        this.changed.emit({animation_clips:clips});
    }
    protected readonly movement = computed(() => this.draft().movement ?? DEFAULT_GAME_INPUT.movement);
    protected readonly inputs = computed(() => this.editor.catalogueFiles().filter(item => item.kind === 'input_actions' && item.asset_id));
    protected readonly canEditInput = computed(() => this.canOpen()('input') && (!this.draft().input_asset ||
        this.inputActionsAvailable() && this.inputs().some(file => file.asset_id === this.draft().input_asset)));
    protected readonly numeric = computed<Field[]>(() => {
        if (this.step() === 'camera' && this.externalCamera()) {
            const result: Field[] = [['camera_distance','Camera distance (m)',.5],
                ['camera_pitch','Downward pitch (°)',1],['smoothing','Follow smoothing (s)',.01]];
            if (this.draft().profile !== 'top_down') result.push(['fov_degrees','Field of view (°)',1]);
            return result;
        }
        if (this.step() !== 'map') return fields[this.step()] ?? [];
        const preset = this.draft().preset;
        const sizes: Field[] = preset === 'selection' ? [] : preset === 'sketch' ? [['cell_size', 'Cell size (m)', .5]]
            : [['width', 'Width (m)', 1], ['depth', 'Depth (m)', 1]];
        if (preset !== 'selection' && preset !== 'platform') sizes.push(['wall_height', 'Wall height (m)', .5]);
        return [...sizes, ['rotation_degrees', 'Rotation (°)', 5], ['scale', 'Scale', .1]];
    });

    protected chooseBehavior(value: string): void {
        this.changed.emit({
            npc_companion: value === 'follow',
            npc_arrival: value === 'follow' ? 1.4 : .15,
            npc_patrol: value === 'patrol' ? {wait_seconds: 1, pause_distance: 0} : null,
        });
    }

    protected chooseLayout(value: string): void {
        const preset = value as Preset;
        const grid = this.draft().grid;
        this.changed.emit({preset, grid: preset === 'sketch' && !grid.length ? resizeGrid([], 10, 10) : grid});
    }

    protected setNumber(key: Numeric, value: number): void {
        this.changed.emit({[key]: value});
    }

    protected position(key: 'origin' | 'spawn' | keyof typeof this.positions, axis: number, value: number): void {
        const point: Point = [...this.draft()[key]];
        point[axis] = value;
        this.changed.emit({[key]: point});
    }

    protected setMovement(axis: MovementAxis, value: string): void {
        this.changed.emit({movement: {...this.movement(), [axis]: value}});
    }

    protected useMovement(arrows: boolean): void {
        this.changed.emit({movement: arrows
            ? {positive_x: 'arrow_right', negative_x: 'arrow_left', negative_y: 'arrow_down', positive_y: 'arrow_up'}
            : DEFAULT_GAME_INPUT.movement});
    }
}
