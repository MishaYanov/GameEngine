import {Component, computed, inject, input, linkedSignal, signal} from '@angular/core';
import {form, FormField} from '@angular/forms/signals';
import {parseF32} from '../../../../core/editor/authoring-number';
import type {Vec3} from '../../../../core/editor/editor.models';
import {SceneEditingService} from '../scene-editing.service';
import {pathGeometry, type PathRecipe} from './path-geometry';
import {diagram} from './path-placement';

@Component({
    selector: 'editor-path-generator',
    imports: [FormField],
    templateUrl: './path-generator.html',
    styleUrl: './path-inspector.scss',
})
export class PathGenerator {
    readonly context = input.required<string>();
    readonly points = input.required<readonly Vec3[]>();
    readonly closed = input.required<boolean>();
    readonly smooth = input.required<boolean>();
    readonly side = input.required<boolean>();
    readonly editable = input.required<boolean>();
    protected readonly editing = inject(SceneEditingService);
    protected readonly open = signal(false);
    protected readonly options = linkedSignal(() => {
        this.context();
        const recipe = this.editing.pathRun()?.recipe;
        return {kind: recipe?.kind ?? 'obstacle', width: String(recipe?.width ?? 1),
            height: String(recipe?.height ?? 2), count: String(recipe?.count ?? 6)};
    });
    protected readonly fields = form(this.options);
    protected readonly recipe = computed<PathRecipe>(() => {
        const {kind, width, height, count} = this.options();
        return {
            kind, width: parseF32(width) ?? 0, count: /^\d+$/.test(count) ? Number(count) : 0,
            height: kind === 'trigger' || kind === 'landmark' ? 1 : parseF32(height) ?? 0,
            points: this.points(), closed: this.closed(), smooth: this.smooth(),
        };
    });
    protected readonly preview = computed(() => {
        const geometry = pathGeometry(this.recipe());
        if (typeof geometry === 'string') return {error: geometry};
        const positions = geometry.transforms.map(transform => transform.position);
        return {error: '', sketch: diagram(geometry.path, positions, this.side())};
    });
    protected readonly canRegenerate = computed(() => {
        const run = this.editing.pathRun();
        return run && run.recipe.kind === this.recipe().kind && run.keys.length === this.recipe().count;
    });

    protected choose(kind: string): void {
        if (kind === 'wall' || kind === 'landmark' || kind === 'obstacle' || kind === 'trigger') {
            this.options.update(value => ({...value, kind}));
        }
    }
}
