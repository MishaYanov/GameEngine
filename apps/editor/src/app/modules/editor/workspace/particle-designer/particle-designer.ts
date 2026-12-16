import {DecimalField, DecimalInput, DecimalValidation} from '../../../../shared/decimal-input';
import {afterNextRender, afterRenderEffect, Component, computed, DestroyRef, DOCUMENT, effect, ElementRef, inject, Injector, signal, viewChild} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {
    PARTICLE_SPAWN_RADIUS_ERROR,
    MAX_PARTICLE_LIFETIME_KEYS,
    MAX_PARTICLE_SHEET_AXIS,
    MAX_PARTICLE_SHEET_FPS,
    particleAppearanceAt,
    particleSpaceHint,
    particleSpawnRadius
} from '../../../../core/editor/particle-emitter.models';
import {
    draftFieldError, lifetimeCurveFromDraft, lifetimeKeyDraft, PARTICLE_FIELDS, PARTICLE_PRESETS,
    PARTICLE_VARIATION_FIELDS, particleVariationFromDraft, spriteSheetFromDraft, type ParticleLifetimeKeyDraft,
} from './particle-designer.models';
import {ParticleDesignerSession} from './particle-designer-session';
import {ParticlePreviewCanvas} from './particle-preview-canvas';
import {EditorParticleSpritePicker} from './particle-sprite-picker';
import {ParticleCollisionFields} from './particle-collision-fields';

@Component({
    selector: 'editor-particle-designer',
    imports: [DecimalField, DecimalValidation, DecimalInput, EditorDialog, FormField, ParticlePreviewCanvas, EditorParticleSpritePicker, ParticleCollisionFields],
    templateUrl: './particle-designer.html',
    styleUrl: './particle-designer.scss',
    host: {'(keydown)': 'saveShortcut($event)'},
})
export class ParticleDesigner {
    protected readonly session = inject(ParticleDesignerSession);
    protected readonly fields = form(this.session.draft);
    protected readonly numberFields = PARTICLE_FIELDS;
    protected readonly particleSpaceHint = particleSpaceHint;
    protected readonly presets = PARTICLE_PRESETS;
    protected readonly dialogConfig = {width: '58rem', height: '44rem'};
    protected readonly variationFields = PARTICLE_VARIATION_FIELDS;
    protected readonly maxSheetAxis = MAX_PARTICLE_SHEET_AXIS;
    protected readonly maxSheetFps = MAX_PARTICLE_SHEET_FPS;
    protected readonly invalidSheet = computed(() => this.session.draft().sheet.enabled &&
        spriteSheetFromDraft(this.session.draft().sheet) === null);
    protected readonly invalidVariation = computed(() => particleVariationFromDraft(this.session.draft().variation) === null);
    protected readonly running = signal(true);
    protected readonly scenePreview = signal(false);
    protected readonly restart = signal(0);
    protected readonly maximumLifetimeKeys = MAX_PARTICLE_LIFETIME_KEYS;
    protected readonly lifetimeCurveInvalid = computed(() => lifetimeCurveFromDraft(this.session.draft().lifetime_keys) === null);
    protected readonly lifetimeFields = [
        {key: 'time', label: 'Normalized time'}, {key: 'size_scale', label: 'Size scale'},
        {key: 'opacity', label: 'Opacity'}, {key: 'red', label: 'Red'},
        {key: 'green', label: 'Green'}, {key: 'blue', label: 'Blue'},
    ] as const satisfies readonly {key: keyof ParticleLifetimeKeyDraft; label: string}[];
    private readonly reviewButton = viewChild<ElementRef<HTMLButtonElement>>('keepEditingButton');
    private readonly document = inject(DOCUMENT);
    private readonly injector = inject(Injector);
    private readonly destroy = inject(DestroyRef);
    private focusBeforeReview: HTMLElement | null = null;

    constructor() {
        effect(() => this.session.updateScenePreview(this.scenePreview(), this.running(), this.restart()));
        afterRenderEffect(() => {
            if (!this.session.closeReview()) return;
            const button = this.reviewButton()?.nativeElement;
            if (!button) return;
            const active = this.document.activeElement;
            if (active instanceof HTMLElement && active !== button) this.focusBeforeReview = active;
            button.focus({preventScroll: true});
        });
    }

    protected setDialogOpen(open: boolean): void {
        if (!open) this.session.discardAndClose();
    }

    protected didClose(): void {
        this.scenePreview.set(false);
        this.running.set(true);
        this.restart.set(0);
        this.focusBeforeReview = null;
    }

    protected keepEditing(): void {
        const previous = this.focusBeforeReview;
        this.focusBeforeReview = null;
        this.session.keepEditing();
        this.restoreFocus(previous);
    }

    protected async importSprite(opener: HTMLButtonElement): Promise<void> {
        await this.session.importSprite();
        this.restoreFocus(opener);
    }

    private restoreFocus(target: HTMLElement | null): void {
        if (this.destroy.destroyed || !target) return;
        afterNextRender(() => {
            if (this.session.active() && !this.session.closeReview() && target.isConnected) target.focus({preventScroll: true});
        }, {injector: this.injector});
    }

    protected togglePreview(): void {
        this.running.update(running => !running);
    }

    protected restartPreview(): void {
        this.restart.update(token => token + 1);
    }

    protected saveShortcut(event: KeyboardEvent): void {
        if (event.defaultPrevented || event.isComposing || event.repeat || event.code !== 'KeyS' ||
            event.ctrlKey === event.metaKey || event.altKey || event.shiftKey || !this.session.active()) return;
        event.preventDefault();
        event.stopPropagation();
        void this.session.apply(false, true);
    }

    protected spawnRadiusError(): string | null {
        return particleSpawnRadius(this.session.draft().spawn) === null ? PARTICLE_SPAWN_RADIUS_ERROR : null;
    }

    protected fieldError(field: typeof PARTICLE_FIELDS[number]): string | null {
        return draftFieldError(this.session.draft(), field);
    }

    protected changeLifetimeKey(index: number, field: keyof ParticleLifetimeKeyDraft, value: string): void {
        this.session.draft.update(draft => ({...draft,
            lifetime_keys: draft.lifetime_keys.map((key, offset) => offset === index ? {...key, [field]: value} : key),
        }));
    }

    protected addLifetimeKey(): void {
        const candidate = this.session.candidate();
        const curve = candidate?.lifetime_curve;
        if (!candidate || !curve || curve.length >= MAX_PARTICLE_LIFETIME_KEYS) return;
        let widest = 1;
        for (let index = 2; index < curve.length; index++) {
            if (curve[index].time - curve[index - 1].time > curve[widest].time - curve[widest - 1].time) widest = index;
        }
        const time = (curve[widest].time + curve[widest - 1].time) / 2;
        const key = lifetimeKeyDraft(particleAppearanceAt(candidate, time));
        this.session.draft.update(draft => ({...draft,
            lifetime_keys: [...draft.lifetime_keys.slice(0, widest), key, ...draft.lifetime_keys.slice(widest)],
        }));
    }

    protected removeLifetimeKey(index: number): void {
        this.session.draft.update(draft => index > 0 && index < draft.lifetime_keys.length - 1
            ? {...draft, lifetime_keys: draft.lifetime_keys.filter((_, offset) => offset !== index)} : draft);
    }
}
