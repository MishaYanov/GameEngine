import {Component, computed, inject, input, linkedSignal, output, signal} from '@angular/core';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';

export interface PatrolParameters {arrival: string; wait: string; pause: string}
export interface EncounterParameters {response: string; action: string; delay: string; duration: string}
type Parameters = PatrolParameters | EncounterParameters;
interface Preset {name: string; parameters: Parameters}

function read(text: string | null, keys: string[]): Preset[] {
    if (!text) return [];
    if (text.length > 65536) throw new Error();
    const values: unknown = JSON.parse(text);
    if (!Array.isArray(values) || values.length > 32 || !values.every(value =>
        typeof value?.name === 'string' && value.name.trim() && value.name.length <= 64 &&
        value.parameters && Object.keys(value.parameters).length === keys.length &&
        keys.every(key => typeof value.parameters[key] === 'string' && value.parameters[key].length <= 128))) {
        throw new Error();
    }
    if (new Set(values.map(item => item.name)).size !== values.length) throw new Error();
    return values;
}

/** Presets populate editable fields only. The receiving inspector validates the draft against its own scene. */
@Component({
    selector: 'editor-encounter-presets',
    styleUrl: './machine-editor.scss',
    template: `
        @if (key()) {
            <details #panel (toggle)="open.set(panel.open)">
                <summary>Saved {{kind()}} presets</summary>
                @if (open()) {
                    <fieldset [disabled]="disabled()">
                        <legend>Settings on this device for this project</legend>
                        <p>Object references stay in the current scene.</p>
                        @if (library(); as list) {
                            <label>Preset name<input #title maxlength="64" [value]="name()" (input)="name.set(title.value)"/></label>
                            <button type="button" [disabled]="!canSave() || !name().trim()" (click)="write()">
                                {{exists() ? 'Replace preset' : 'Save preset'}}
                            </button>
                            @for (item of list; track item.name) {
                                <button type="button" (click)="load(item)">Load {{item.name}}</button>
                                <button type="button" (click)="write(item.name)">Remove {{item.name}}</button>
                            }
                        } @else { <p role="alert">Unable to read the preset library. Stored data was left intact.</p> }
                        @if (problem()) { <p role="alert">{{problem()}}</p> }
                    </fieldset>
                }
            </details>
        }
    `,
})
export class EncounterPresets {
    readonly kind = input.required<'encounter' | 'patrol'>();
    readonly parameters = input.required<Parameters>();
    readonly disabled = input(false);
    readonly canSave = input(false);
    readonly patrol = output<PatrolParameters>();
    readonly encounter = output<EncounterParameters>();
    private readonly project = inject(WORKSPACE_LAYOUT_SCOPE, {optional: true});
    protected readonly open = signal(false);
    protected readonly key = computed(() => {
        const scope = this.project?.();
        return typeof scope === 'string' ? 'game-engine.' + this.kind() + '.v1.' + scope : null;
    });
    protected readonly name = linkedSignal({source: this.key, computation: () => ''});
    protected readonly problem = linkedSignal({source: this.key, computation: () => ''});
    private readonly revision = signal(0);
    private readonly keys = computed(() => this.kind() === 'patrol' ?
        ['arrival', 'wait', 'pause'] : ['response', 'action', 'delay', 'duration']);
    protected readonly library = computed(() => {
        this.revision();
        const key = this.key();
        try { return key ? read(localStorage.getItem(key), this.keys()) : null; }
        catch { return null; }
    });
    protected readonly exists = computed(() => this.library()?.some(item => item.name === this.name().trim()));

    protected load(item: Preset): void {
        this.name.set(item.name);
        if ('arrival' in item.parameters) this.patrol.emit({...item.parameters});
        else this.encounter.emit({...item.parameters});
    }

    protected write(remove?: string): void {
        const key = this.key(), current = this.library(), name = remove ?? this.name().trim();
        if (!key || !current || !name || this.disabled() || (!remove && !this.canSave())) return;
        const next = current.filter(item => item.name !== name);
        if (!remove) next.push({name, parameters: this.parameters()});
        try {
            if (next.length > 32) throw new Error('Remove a preset to make space for another.');
            if (JSON.stringify(read(localStorage.getItem(key), this.keys())) !== JSON.stringify(current)) {
                throw new Error('Presets changed elsewhere. Review the refreshed list before saving.');
            }
            const text = JSON.stringify(next);
            read(text, this.keys());
            localStorage.setItem(key, text);
            this.problem.set('');
        } catch (cause) {
            this.problem.set(cause instanceof Error && cause.message || 'Could not save this preset.');
        } finally {
            this.revision.update(value => value + 1);
        }
    }
}
