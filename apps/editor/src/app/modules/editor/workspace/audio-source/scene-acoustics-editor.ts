import {DecimalField, DecimalValidation} from '../../../../shared/decimal-input';
import {afterNextRender, Component, computed, DestroyRef, ElementRef, inject, Injector, input, linkedSignal, signal, viewChild} from '@angular/core';
import {form, FormField, readonly as readOnlyField} from '@angular/forms/signals';
import {EditorService} from '../../../../core/editor/editor.service';
import {type AcousticZone, MAX_ACOUSTIC_ZONES, SCENE_ACOUSTICS_COMMAND} from '../../../../core/editor/scene-acoustics.models';
import {SceneEditingService} from '../scene-editing.service';
import {acousticAxes, acousticRoomFields, acousticZoneDraft, acousticZoneFromDraft, equalAcousticZone} from './acoustic-zone-draft';

const EMPTY_ZONES: readonly AcousticZone[] = [];

@Component({
    selector: 'editor-scene-acoustics-editor',
    imports: [DecimalField, DecimalValidation, FormField],
    templateUrl: './scene-acoustics-editor.html',
    styles: `
        :host { display: block; margin-block-start: .75rem; }
        fieldset { display: grid; gap: .5rem; min-inline-size: 0; }
        .zone-selection, .actions { display: flex; flex-wrap: wrap; gap: .5rem; }
        .fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(7rem, 100%), 1fr)); gap: .5rem; }
        .fields label { display: grid; gap: .25rem; }
        .fields input { box-sizing: border-box; inline-size: 100%; }
        p { margin-block: 0; }
    `,
})
export class SceneAcousticsEditor {
    readonly editable = input(false);
    protected readonly axes = acousticAxes;
    protected readonly roomFields = acousticRoomFields;
    private readonly editor = inject(EditorService);
    private readonly editing = inject(SceneEditingService, {optional: true});
    private readonly destroy = inject(DestroyRef);
    private readonly injector = inject(Injector);
    private readonly host = inject<ElementRef<HTMLElement>>(ElementRef);
    private readonly identifier = viewChild<ElementRef<HTMLInputElement>>('identifier');
    private readonly zonePicker = viewChild<ElementRef<HTMLSelectElement>>('zonePicker');
    private readonly addButton = viewChild.required<ElementRef<HTMLButtonElement>>('addButton');
    protected readonly supported = computed(() => this.editor.capabilities()?.commands?.some(command =>
        command.name === SCENE_ACOUSTICS_COMMAND) === true);
    private readonly scope = computed(() => ({
        generation: this.editor.workspaceGeneration(),
        scene: this.editor.snapshot()?.active_scene_id ?? null,
    }), {equal: (a, b) => a.generation === b.generation && a.scene === b.scene});
    private readonly context = computed(() => ({scope: this.scope(),
        zones: this.editor.snapshot()?.document.environment?.acoustics?.zones ?? EMPTY_ZONES,
    }), {equal: (a, b) => a.scope === b.scope && a.zones.length === b.zones.length &&
        a.zones.every((zone, index) => equalAcousticZone(zone, b.zones[index]))});
    protected readonly zones = computed(() => this.context().zones);
    protected readonly selection = linkedSignal({source: this.context, computation: (context, previous): string | null =>
        context.zones.find(zone => previous?.source.scope === context.scope && zone.id === previous.value)?.id ??
            context.zones[0]?.id ?? null});
    protected readonly selectedZone = computed(() => this.zones().find(zone => zone.id === this.selection()) ?? null);
    private readonly savedDraft = computed(() => {
        this.scope();
        return acousticZoneDraft(this.selection() ?? '', this.selectedZone());
    });
    private readonly draft = linkedSignal(this.savedDraft);
    protected readonly fields = form(this.draft, path => readOnlyField(path.id, () => this.selectedZone() !== null));
    protected readonly busy = signal(false);
    protected readonly error = linkedSignal<string | null>(() => { this.context(); this.selection(); return null; });
    protected readonly canEdit = computed(() => this.editable() && this.supported() && !this.busy() &&
        this.editor.snapshot()?.mode === 'edit');
    protected readonly draftOpen = computed(() => this.selection() !== null &&
        (this.selectedZone() === null || JSON.stringify(this.draft()) !== JSON.stringify(this.savedDraft())));
    protected readonly canAdd = computed(() => this.canEdit() && !this.draftOpen() && this.zones().length < MAX_ACOUSTIC_ZONES);
    private readonly candidate = computed((): {zone: AcousticZone | null; error: string | null} => {
        if (this.selection() === null) return {zone: null, error: null};
        try {
            const zone = acousticZoneFromDraft(this.draft());
            if (this.zones().some(existing => existing.id === zone.id && existing !== this.selectedZone())) {
                throw new Error('Zone IDs must be unique in this scene.');
            }
            return {zone, error: null};
        } catch (error) {
            return {zone: null, error: error instanceof Error ? error.message : String(error)};
        }
    });
    protected readonly validation = computed(() => this.candidate().error);
    protected readonly canApply = computed(() => {
        const candidate = this.candidate().zone;
        const saved = this.selectedZone();
        return this.canEdit() && candidate !== null && (saved ? !equalAcousticZone(saved, candidate) : this.zones().length < MAX_ACOUSTIC_ZONES);
    });

    protected select(id: string): void {
        if (this.canEdit() && !this.draftOpen() && this.zones().some(zone => zone.id === id)) this.selection.set(id);
    }

    protected add(): void {
        if (!this.canAdd()) return;
        let suffix = 1;
        while (this.zones().some(zone => zone.id === `room-${suffix}`)) suffix++;
        const id = `room-${suffix}`;
        this.selection.set(id);
        afterNextRender(() => {
            if (this.canEdit() && this.selection() === id) this.identifier()?.nativeElement.focus();
        }, {injector: this.injector});
    }

    protected discard(): void {
        this.draft.set(this.savedDraft());
        if (!this.selectedZone()) {
            this.selection.set(this.zones()[0]?.id ?? null);
        }
        this.restoreZoneFocus();
    }

    protected async apply(): Promise<void> {
        const zone = this.candidate().zone;
        if (!this.canApply() || !zone) return;
        const previous = this.selectedZone();
        const next = previous ? this.zones().map(item => item === previous ? zone : item) : [...this.zones(), zone];
        await this.commit(next, zone.id);
    }

    protected async remove(): Promise<void> {
        const zone = this.selectedZone();
        if (this.canEdit() && !this.draftOpen() && zone) await this.commit(this.zones().filter(item => item !== zone), null);
    }

    private restoreZoneFocus(): void {
        const scope = this.scope();
        afterNextRender(() => {
            if (!this.canEdit() || this.scope() !== scope) return;
            const host = this.host.nativeElement;
            const active = host.ownerDocument.activeElement;
            if (active !== host.ownerDocument.body && !host.contains(active)) return;
            (this.zonePicker()?.nativeElement ?? this.addButton().nativeElement).focus();
        }, {injector: this.injector});
    }

    private async commit(zones: readonly AcousticZone[], selectAfter: string | null): Promise<void> {
        const context = this.context();
        const selection = this.selection();
        const sceneRevision = this.editor.snapshot()?.scene_revision;
        const owns = () => !this.destroy.destroyed && this.context() === context && this.selection() === selection;
        const commit = async () => {
            const snapshot = this.editor.snapshot();
            // Scene editing deliberately reports itself unavailable while it owns this transition.
            if (!owns() || !this.supported() || snapshot?.mode !== 'edit' || snapshot.transaction) return;
            if (sceneRevision !== snapshot.scene_revision) throw new Error('The scene changed. Review the acoustic zone and try again.');
            await this.editor.execute({type: SCENE_ACOUSTICS_COMMAND, acoustics: zones.length ? {zones} : null},
                context.scope.generation, snapshot.revision);
            if (!this.destroy.destroyed && this.scope() === context.scope) {
                if (this.zones().some(zone => zone.id === selectAfter)) this.selection.set(selectAfter);
                this.restoreZoneFocus();
            }
        };
        this.busy.set(true);
        this.error.set(null);
        try {
            if (this.editing) {
                const accepted = await this.editing.withCommittedEdit(commit);
                if (!accepted && owns()) this.error.set(this.editing.error() ?? 'Finish the current scene edit and try again.');
            } else await commit();
        } catch (error) {
            if (owns()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (!this.destroy.destroyed) this.busy.set(false);
        }
    }
}
