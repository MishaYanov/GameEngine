import {afterNextRender, Component, computed, ElementRef, inject, Injector, input, linkedSignal, output, viewChild} from '@angular/core';
import {
    type MaterialAsset, type MaterialDefinition, type MaterialValue, MATERIAL_SUFFIX, MAX_MATERIAL_PARAMETERS,
    validMaterialPath,
} from '../../../../core/editor/material-assets.models';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import type {SearchPickerOption} from '../../../../shared/components/search-picker/search-picker';
import {
    FLOAT_PRESETS, MASK_HINT, MASK_PRESETS, MATERIAL_TYPES, newParameter, parameterDrafts, type ParameterDraft, parametersFromDraft,
    REFLECTION_HINT, REFLECTION_PRESETS,
} from './material-draft';
import {MaterialValueFields} from './material-value-fields';
import {formatEffect, parseEffectSource} from './material-effect-draft';
import {MaterialEffectEditor} from './material-effect-editor';
import type {GraphDocument} from '../../../../shared/components/graph/graph.models';
import {shaderGraphProblem} from './shader-graph-draft';

export interface MaterialEdit {
    readonly existing: MaterialAsset | null;
    readonly path: string;
    readonly definition: MaterialDefinition;
}

@Component({
    selector: 'editor-material-definition-dialog',
    imports: [EditorDialog, MaterialValueFields, MaterialEffectEditor],
    templateUrl: './material-definition-dialog.html',
    styleUrl: './material-fields.scss',
})
export class MaterialDefinitionDialog {
    readonly edit = input.required<MaterialEdit | null>();
    readonly textures = input.required<readonly SearchPickerOption[]>();
    readonly pending = input(false);
    readonly legacyGraph = input<GraphDocument>();
    readonly error = input<string | null>(null);
    readonly save = output<MaterialEdit>();
    readonly dismissed = output<void>();
    private readonly injector = inject(Injector);
    private readonly keepButton = viewChild<ElementRef<HTMLButtonElement>>('keep');
    private readonly content = viewChild<ElementRef<HTMLElement>>('content');
    private readonly effectEditor = viewChild(MaterialEffectEditor);
    protected readonly dialogConfig = computed(() => ({width: this.shaderGraph() ? '60rem' : '38rem'}));
    protected readonly maxParameters = MAX_MATERIAL_PARAMETERS;
    protected readonly types = Object.entries(MATERIAL_TYPES);
    protected readonly masks = MASK_PRESETS;
    protected readonly reflections = REFLECTION_PRESETS;
    protected readonly reflectionHint = REFLECTION_HINT;
    protected readonly floats = FLOAT_PRESETS;
    protected readonly maskHint = MASK_HINT;
    protected readonly confirming = linkedSignal({source: this.edit, computation: () => false});
    protected readonly existing = linkedSignal(() => this.edit()?.existing ?? null);
    protected readonly path = linkedSignal(() => this.edit()?.path ?? '');
    private readonly initial = computed(() => parameterDrafts(this.edit()?.definition.parameters ?? {}));
    protected readonly rows = linkedSignal(() => this.initial());
    protected readonly names = computed(() => new Set(this.rows().map(row => row.name)));
    private readonly initialSource = computed(() => formatEffect(this.edit()?.definition.effect));
    protected readonly effectSource = linkedSignal({source: this.edit, computation: edit => formatEffect(edit?.definition.effect)});
    protected readonly shaderGraph = linkedSignal({source: this.edit, computation: edit => edit?.definition.shader_graph ?? null});
    protected readonly dirty = computed(() => this.rows() !== this.initial() || this.path() !== this.edit()?.path ||
        this.effectSource() !== this.initialSource() || this.shaderGraph() !== (this.edit()?.definition.shader_graph ?? null));
    protected readonly candidate = computed<{definition: MaterialDefinition | null; problem: string | null}>(() => {
        const path = this.path().trim();
        if (!this.existing() && !validMaterialPath(path))
            return {problem: 'Choose an asset-relative path in an existing folder, such as stone.material.json.', definition: null};
        try {
            const parameters = parametersFromDraft(this.rows());
            const source = this.effectSource();
            const graph = this.shaderGraph();
            if (graph) {
                if (source !== null) return {problem: 'Choose one shader graph or one effect.', definition: null};
                const problem = shaderGraphProblem(graph);
                if (problem) return {problem, definition: null};
                return {problem: null, definition: {schema_version: 1, parameters, shader_graph: graph}};
            }
            return {problem: null, definition: {
                schema_version: 1, parameters, ...(source === null ? {} : {effect: parseEffectSource(source)}),
            }};
        } catch (cause) {
            return {problem: cause instanceof Error ? cause.message : String(cause), definition: null};
        }
    });
    protected readonly ready = computed(() => {
        const definition = this.candidate().definition;
        if (!definition || this.effectEditor()?.migrating()) return false;
        return (!definition.effect && !definition.shader_graph) || this.effectEditor()?.approvedDefinition() === definition;
    });

    protected replace(index: number, row: ParameterDraft): void {
        this.rows.update(rows => rows.map((other, i) => i === index ? row : other));
    }

    protected rename(index: number, name: string): void {
        this.replace(index, {...this.rows()[index], name});
    }

    protected changeType(index: number, type: string): void {
        if (Object.hasOwn(MATERIAL_TYPES, type))
            this.replace(index, newParameter(this.rows()[index].name, type as MaterialValue['type']));
    }

    protected add(preset?: ParameterDraft): void {
        if (this.pending() || this.rows().length >= MAX_MATERIAL_PARAMETERS ||
            (preset && this.names().has(preset.name))) return;
        let number = 1;
        while (this.names().has('parameter_' + number)) number++;
        const row = preset ? {name: preset.name, type: preset.type, values: preset.values}
            : newParameter('parameter_' + number, 'float');
        this.rows.update(rows => [...rows, row]);
        afterNextRender(() => {
            const last = this.content()?.nativeElement.querySelector('fieldset:last-of-type');
            last?.querySelector<HTMLInputElement>(preset ? 'editor-material-value-fields input' : 'input[name="parameter"]')?.select();
        }, {injector: this.injector});
    }

    protected remove(index: number): void {
        this.rows.update(rows => rows.filter((_, i) => index !== i));
    }

    protected saveCopy(): void {
        this.existing.set(null);
        this.path.update(path => path.slice(0, -MATERIAL_SUFFIX.length) + '-copy' + MATERIAL_SUFFIX);
    }

    protected submit(): void {
        const definition = this.candidate().definition;
        if (!definition || !this.ready() || this.pending() || this.confirming() || !this.edit()) return;
        this.save.emit({path: this.path().trim(), definition, existing: this.existing()});
    }

    protected review(confirm: boolean): void {
        if (this.pending()) return;
        this.confirming.set(confirm);
        afterNextRender(() => (confirm ? this.keepButton() : this.content())?.nativeElement.focus(), {injector: this.injector});
    }
}
