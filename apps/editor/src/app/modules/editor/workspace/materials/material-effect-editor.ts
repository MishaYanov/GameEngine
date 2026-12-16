import {Component, computed, effect, ElementRef, inject, input, linkedSignal, model, signal, viewChild} from '@angular/core';
import {parseF32} from '../../../../core/editor/authoring-number';
import {EditorService} from '../../../../core/editor/editor.service';
import type {MaterialDefinition} from '../../../../core/editor/material-assets.models';
import type {MaterialEffectPreview} from '../../../../core/editor/material-effect.models';
import {formatEffect, INVERT_BASE, UV_BLEND} from './material-effect-draft';

interface PreviewRequest {
    readonly definition: MaterialDefinition;
    readonly seconds: number;
    readonly generation: number;
}

interface PreviewResult {
    readonly request: PreviewRequest;
    readonly error: string | null;
}

@Component({
    selector: 'editor-material-effect-editor',
    templateUrl: './material-effect-editor.html',
    styleUrls: ['./material-fields.scss', './material-effect-editor.scss'],
})
export class MaterialEffectEditor {
    readonly source = model.required<string | null>();
    readonly definition = input.required<MaterialDefinition | null>();
    readonly context = input.required<MaterialDefinition>();
    readonly problem = input<string | null>(null);
    readonly disabled = input(false);
    private readonly editor = inject(EditorService);
    private readonly canvas = viewChild<ElementRef<HTMLCanvasElement>>('image');
    private readonly session = computed(() => ({context: this.context(), generation: this.editor.workspaceGeneration()}));
    protected readonly seconds = linkedSignal({source: this.session, computation: () => '0'});
    protected readonly lastGood = linkedSignal({source: this.session, computation: (): MaterialEffectPreview | null => null});
    protected readonly parameters = computed(() => Object.entries(this.lastGood()?.reflection.parameters ?? {}));
    protected readonly uv = formatEffect(UV_BLEND);
    protected readonly invert = formatEffect(INVERT_BASE);
    private readonly request = computed<PreviewRequest | null>(() => {
        const definition = this.definition();
        const seconds = parseF32(this.seconds());
        if (!definition?.effect || seconds === null) return null;
        return {definition, seconds, generation: this.session().generation};
    });
    private readonly result = signal<PreviewResult | null>(null);
    readonly approvedDefinition = computed(() => {
        const result = this.result();
        return result && !result.error && result.request === this.request() ? result.request.definition : null;
    });
    protected readonly diagnostic = computed(() => {
        if (this.source() === null) return null;
        if (this.problem()) return this.problem();
        if (!this.request()) return 'Enter a finite preview time in seconds.';
        const result = this.result();
        return result && result.request === this.request() ? result.error : null;
    });

    constructor() {
        effect(onCleanup => {
            if (this.source() === null) {
                this.lastGood.set(null);
                return;
            }
            const request = this.request();
            if (!request) return;
            let active = true;
            const timer = setTimeout(() => {
                void this.editor.previewMaterialEffect(request.definition, request.seconds, request.generation).then(
                    preview => {
                        if (!active || request !== this.request()) return;
                        this.lastGood.set(preview);
                        this.result.set({request, error: null});
                    },
                    cause => {
                        if (!active || request !== this.request()) return;
                        const error = cause instanceof Error ? cause.message : String(cause);
                        this.result.set({request, error: error || 'Effect compilation failed.'});
                    },
                );
            }, 180);
            onCleanup(() => {
                active = false;
                clearTimeout(timer);
            });
        });
        effect(() => {
            const canvas = this.canvas()?.nativeElement;
            const preview = this.lastGood();
            if (!canvas || !preview) return;
            const context = canvas.getContext('2d');
            if (!context) return;
            const frame = context.createImageData(preview.size, preview.size);
            for (let i = 0, j = 0; i < preview.rgb.length; i += 3, j += 4) {
                frame.data[j] = preview.rgb[i];
                frame.data[j + 1] = preview.rgb[i + 1];
                frame.data[j + 2] = preview.rgb[i + 2];
                frame.data[j + 3] = 255;
            }
            context.putImageData(frame, 0, 0);
        });
    }
}
