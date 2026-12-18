import {Component, input, output} from '@angular/core';
import type {ProjectTemplate} from '../../core/project/project.service';

const templates = [
    {id: 'blank', name: 'Blank project', description: 'An empty scene with a game camera.'},
    {id: 'first_playable', name: 'First Playable', description: 'A room, a key, a gate and an editable HUD.'},
    {id: 'crossroads', name: 'Crossroads', description: 'A village, a forest and a playable survival quest.'},
    {id: 'gameplay_blank', name: 'Gameplay · Blank', description: 'Write your own rules in a Rust module.'},
    {id: 'gameplay_counter', name: 'Gameplay · Counter', description: 'Watch a live clock update the HUD.'},
    {id: 'cinder_oath', name: 'Cinder Oath', description: 'An editable copy of the demo game.'},
] as const;

@Component({
    selector: 'app-project-setup-preview',
    template: `
        @for (template of templates; track template.id) {
            @if ((template.id !== 'cinder_oath' || demoAvailable()) &&
                (!template.id.startsWith('gameplay_') || gameplayAvailable())) {
                <button type="button" [disabled]="disabled()" [attr.aria-pressed]="selected() === template.id"
                        (click)="picked.emit(template.id)">
                    <svg viewBox="0 0 260 108" aria-hidden="true" [class]="template.id">
                        <path class="horizon" d="M0 62h260v46H0z"/>
                        <path class="grid" d="M0 62h260M0 68h260M0 79h260M0 97h260M130 62v46M99 62l-52 46m114-46 52 46M69 62 0 94m191-32 69 32M39 62 0 73m221-11 39 11"/>
                        @switch (template.id) {
                            @case ('blank') {
                                <path class="shade" d="m130 82 30-16 42 7-30 17z"/>
                                <path class="face" d="m130 16 30 16v34l-30 16-30-16V32z"/>
                                <path class="shade" d="m130 48 30-16v34l-30 16z"/>
                                <path class="line" d="m130 16 30 16v34l-30 16-30-16V32zm0 66V48l30-16m-30 16-30-16"/>
                            }
                            @case ('first_playable') {
                                <path class="face" d="M87 73V19h77v54h-14V31h-49v42z"/>
                                <path class="shade" d="M164 19l11 7v47h-11zm-63 12h49v42h-49z"/>
                                <path class="line" d="M87 73V19h77v54m0-54 11 7v47M101 73V31h49v42"/>
                                <path class="key" d="M132 45a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-7 7v15m0-8h5m-5 6h4"/>
                            }
                            @case ('crossroads') {
                                <path class="face" d="M0 62 47 31 73 49 125 21 187 53 223 29 260 60V64H0z"/>
                                <path class="shade" d="M0 62 70 51 160 70 260 48V108H0z"/>
                                <path class="face" d="M55 77V52L72 36H99L117 52V77ZM150 67V49L164 36H181L194 49V67Z"/>
                                <path class="line" d="M55 77V52L72 36H99L117 52V77H55L55 52H117M85 77V52L72 36M67 77V63H76V77
                                    M144 49L163 33L180 49V67H149V49H194L181 33H163M39 73V48M24 64L39 24L54 64ZM210 78V52M192 66L210 17L228 66Z"/>
                                <path class="key" d="M97 62H105M129 48V42M133 73L99 108M140 73L181 108"/>
                            }
                            @case ('gameplay_blank') {
                                <rect class="face" x="82" y="12" width="96" height="67" rx="6"/>
                                <path class="line" d="M82 28h96M90 20h4m5 0h4m5 0h4M113 41l-13 10 13 10m34-20 13 10-13 10"/>
                                <path class="key" d="m135 36-10 30"/>
                            }
                            @case ('gameplay_counter') {
                                <path class="line" d="M130 18V8m-9 0h18m16 20 8-9"/>
                                <circle class="face" cx="130" cy="52" r="34"/>
                                <path class="line" d="M130 22v5m0 50v5m-30-30h5m50 0h5"/>
                                <path class="key" d="M130 30v22l16 9"/>
                            }
                            @case ('cinder_oath') {
                                <path class="face" d="M64 66V42l10-11 10 11v9h15V25l9-11 9 11v16h20V21l10-13 10 13v29h18v-8l9-11 10 11v24z"/>
                                <path class="shade" d="M0 84l94-29 53 13 48-7 65 25v22H0z"/>
                                <path class="key" d="M110 39v-7m38 7V27m-22 57V66"/>
                            }
                        }
                    </svg>
                    <strong>{{ template.name }}</strong>
                    <span>{{ template.description }}</span>
                </button>
            }
        }
    `,
    styleUrl: './project-setup-preview.scss',
})
export class ProjectSetupPreview {
    readonly demoAvailable = input(false);
    readonly gameplayAvailable = input(false);
    readonly selected = input.required<ProjectTemplate>();
    readonly disabled = input(false);
    readonly picked = output<ProjectTemplate>();
    protected readonly templates = templates;
}
