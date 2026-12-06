import {Component, effect, inject, input, linkedSignal, signal} from '@angular/core';
import {NgTemplateOutlet} from '@angular/common';
import {EditorIcon} from '../../../../shared/icons/editor-icon';
import {AssetThumbnails} from './asset-thumbnail';

type Orbit = readonly [number, number];
type Drag = {id: number; x: number; y: number; start: Orbit};
let nextPreview = 0;

@Component({
    selector: 'editor-asset-preview',
    imports: [EditorIcon, NgTemplateOutlet],
    template: `
        <ng-container [ngTemplateOutlet]="controls"/>
        <div class="large" popover="auto" [id]="panelId" role="dialog" aria-label="Expanded asset preview">
            <ng-container [ngTemplateOutlet]="controls" [ngTemplateOutletContext]="{large: true}"/>
        </div>
        <ng-template #controls let-large="large">
        <div class="modes" role="group" aria-label="Asset preview">
            <button type="button" [attr.aria-pressed]="!material()" (click)="material.set(false)">Model</button>
            <button type="button" [attr.aria-pressed]="material()" (click)="material.set(true)">Material</button>
            <output aria-label="Preview yaw and pitch">{{ orbit()[0] }}° / {{ orbit()[1] }}°</output>
            <button type="button" [attr.popovertarget]="panelId" [attr.popovertargetaction]="large ? 'hide' : 'show'"
                    [attr.aria-label]="large ? 'Close expanded preview' : 'Expand asset preview'"
                    [title]="large ? 'Close expanded preview' : 'Expand asset preview'">
                <editor-icon [name]="large ? 'close' : 'maximize'"/>
            </button>
        </div>
        <div class="stage" [attr.aria-busy]="busy()" title="Drag to rotate this preview"
             (pointerdown)="begin($event)" (pointermove)="move($event)"
             (lostpointercapture)="drag = undefined">
            @if (image(); as src) {
                <img [src]="src" [alt]="material() ? 'First base material on a sphere' : 'Saved model preview'" draggable="false"/>
            } @else {
                <span>{{ busy() ? 'Rendering preview…' : 'No preview available' }}</span>
            }
        </div>
        <div class="tools" role="group" aria-label="Rotate asset preview">
            <button type="button" aria-label="Rotate left" title="Rotate left" (click)="turn(-30, 0)"><editor-icon name="arrowLeft"/></button>
            <button type="button" aria-label="Rotate right" title="Rotate right" (click)="turn(30, 0)"><editor-icon name="arrowRight"/></button>
            <button type="button" aria-label="Tilt up" title="Tilt up" (click)="turn(0, -15)"><editor-icon name="arrowUp"/></button>
            <button type="button" aria-label="Tilt down" title="Tilt down" (click)="turn(0, 15)"><editor-icon name="arrowDown"/></button>
            <button type="button" aria-label="Reset preview" title="Reset preview" (click)="orbit.set([0, 0])"><editor-icon name="undo"/></button>
        </div>
        <small>{{ material() ? 'First mesh · Base color only' : 'Saved geometry · Drag to rotate' }}</small>
        </ng-template>
    `,
    styleUrl: './asset-preview.scss',
})
export class AssetPreview {
    readonly path = input.required<string>();
    protected readonly panelId = 'asset-preview-' + nextPreview++;
    protected readonly orbit = linkedSignal({source: this.path, computation: (): Orbit => [0, 0]});
    protected readonly material = signal(false);
    protected readonly image = linkedSignal({
        source: () => [this.path(), this.material()],
        computation: (): string | null => null,
    });
    protected readonly busy = signal(false);
    protected drag?: Drag;

    constructor() {
        const queue = inject(AssetThumbnails);
        effect(cleanup => {
            this.busy.set(true);
            cleanup(queue.subscribe(this.path(), this.material(), image => {
                this.image.set(image);
                this.busy.set(false);
            }, this.orbit()));
        });
    }

    protected begin(event: PointerEvent): void {
        if (!event.isPrimary || event.button !== 0) return;
        (event.currentTarget as HTMLElement).setPointerCapture(event.pointerId);
        this.drag = {id: event.pointerId, x: event.clientX, y: event.clientY, start: this.orbit()};
    }

    protected move(event: PointerEvent): void {
        if (this.drag?.id !== event.pointerId) return;
        const {x, y, start} = this.drag;
        this.turn(Math.round((event.clientX - x) / 10) * 10, Math.round((event.clientY - y) / 10) * 10, start);
    }

    protected turn(horizontal: number, vertical: number, start = this.orbit()): void {
        const yaw = ((start[0] + horizontal) % 360 + 360) % 360;
        const pitch = Math.min(90, Math.max(-90, start[1] + vertical));
        if (yaw !== this.orbit()[0] || pitch !== this.orbit()[1]) this.orbit.set([yaw, pitch]);
    }
}
