import {Component, computed, inject, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import {
    PARTICLE_SPAWN_RADIUS_ERROR,
    MAX_PARTICLE_LIFETIME_KEYS,
    particleAppearanceAt,
    particleSpaceHint,
    particleSpawnRadius
} from '../../../../core/editor/particle-emitter.models';
import {draftFieldError, lifetimeCurveFromDraft, lifetimeKeyDraft, PARTICLE_FIELDS, PARTICLE_PRESETS, type ParticleLifetimeKeyDraft} from './particle-designer.models';
import {ParticleDesignerSession} from './particle-designer-session';
import {ParticlePreviewCanvas} from './particle-preview-canvas';
import {EditorParticleSpritePicker} from './particle-sprite-picker';
import {ParticleCollisionFields} from './particle-collision-fields';

@Component({
    selector: 'editor-particle-designer',
    imports: [EditorDialog, FormField, ParticlePreviewCanvas, EditorParticleSpritePicker, ParticleCollisionFields],
    templateUrl: './particle-designer.html',
    styleUrl: './particle-designer.scss',
})
export class ParticleDesigner {
    protected readonly session = inject(ParticleDesignerSession);
    protected readonly fields = form(this.session.draft);
    protected readonly numberFields = PARTICLE_FIELDS;
    protected readonly particleSpaceHint = particleSpaceHint;
    protected readonly presets = PARTICLE_PRESETS;
    protected readonly dialogConfig = {width: '58rem'};
    protected readonly running = signal(true);
    protected readonly restart = signal(0);
    protected readonly maximumLifetimeKeys = MAX_PARTICLE_LIFETIME_KEYS;
    protected readonly lifetimeCurveInvalid = computed(() => lifetimeCurveFromDraft(this.session.draft().lifetime_keys) === null);
    protected readonly lifetimeFields = [
        {key: 'time', label: 'Normalized time'}, {key: 'size_scale', label: 'Size scale'},
        {key: 'opacity', label: 'Opacity'}, {key: 'red', label: 'Red'},
        {key: 'green', label: 'Green'}, {key: 'blue', label: 'Blue'},
    ] as const satisfies readonly {key: keyof ParticleLifetimeKeyDraft; label: string}[];

    protected setDialogOpen(open: boolean): void {
        if (!open) this.session.discardAndClose();
    }

    protected didClose(): void {
        this.running.set(true);
        this.restart.set(0);
    }

    protected togglePreview(): void {
        this.running.update(running => !running);
    }

    protected restartPreview(): void {
        this.restart.update(token => token + 1);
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
