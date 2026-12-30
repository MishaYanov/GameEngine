import {Component, computed, DestroyRef, inject, input, linkedSignal, output, signal, untracked} from '@angular/core';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';
import {exportPath, importPath, type NamedPath, PATH_BYTES, savedPaths, storePaths} from './path-placement-library';
import type {SceneEntity, Vec3} from '../../../../core/editor/editor.models';
import {Vector3Field, type Vector3Change} from '../../../../shared/components/vector3-field/vector3-field';
import {between, diagram, distribute, endpoints, pathSelectionProblem, type PathPlacement} from './path-placement';
import {SceneEditingService} from '../scene-editing.service';
import {PathGenerator} from './path-generator';

@Component({
    selector: 'editor-path-inspector',
    imports: [Vector3Field, PathGenerator],
    templateUrl: './path-inspector.html',
    styleUrl: './path-inspector.scss',
})
export class PathInspector {
    readonly objects = input.required<readonly SceneEntity[]>();
    readonly context = input.required<string>();
    readonly editable = input(false);
    readonly applied = output<readonly PathPlacement[]>();
    protected readonly open = signal(false);
    protected readonly editing = inject(SceneEditingService, {optional: true});
    private readonly generated = computed(() => this.editing?.pathRun()?.recipe);
    protected readonly side = signal(false);
    private readonly destroy = inject(DestroyRef);
    private readonly project = inject(WORKSPACE_LAYOUT_SCOPE, {optional: true});
    protected readonly storage = computed(() => {
        const scope = this.project?.();
        return typeof scope === 'string' ? 'game-engine.paths.v1.' + scope : null;
    });
    private readonly refresh = signal(0);
    protected readonly library = computed(() => {
        this.refresh();
        const key = this.storage();
        if (!key) return {items: [], error: 'Local saving needs a project identity. You can still import and export paths.'};
        try {
            return {items: savedPaths(key), error: ''};
        } catch {
            return {items: [], error: 'Saved paths are unavailable. No stored data was changed.'};
        }
    });
    protected readonly problem = computed(() => pathSelectionProblem(this.objects()));
    private readonly scope = computed(() => JSON.stringify([
        this.context(), this.objects().map(object => [object.key, object.parent]),
    ]));
    protected readonly points = linkedSignal({source: this.scope, computation: () =>
        this.generated()?.points.slice() ?? endpoints(untracked(this.objects))});
    protected readonly closed = linkedSignal({source: this.scope, computation: () => this.generated()?.closed ?? false});
    protected readonly smooth = linkedSignal({source: this.scope, computation: () => this.generated()?.smooth ?? false});
    private readonly identity = computed(() => JSON.stringify([this.scope(), this.storage()]));
    protected readonly name = linkedSignal({source: this.identity, computation: () => ''});
    protected readonly selected = linkedSignal({source: this.identity, computation: () => ''});
    protected readonly transfer = linkedSignal({source: this.identity, computation: () => ''});
    protected readonly message = linkedSignal({source: this.identity, computation: () => ''});
    protected readonly failure = linkedSignal({source: this.identity, computation: () => ''});
    protected readonly saved = computed(() => this.library().items.find(item => item.name === this.selected()));
    protected readonly existing = computed(() => this.library().items.some(item => item.name === this.name().trim()));
    protected readonly limit = PATH_BYTES;
    private readSerial = 0;
    protected readonly plan = computed(() => distribute(this.points(), this.closed(), this.objects().length, this.smooth()));
    protected readonly sketch = computed(() => {
        const plan = this.plan();
        return plan && diagram(plan.path, plan.positions, this.side());
    });
    protected readonly changed = computed(() => {
        const objects = this.objects();
        return this.plan()?.positions.some((p, i) => p.some((v, axis) => Math.fround(v) !== Math.fround(objects[i].transform.position[axis])));
    });
    private initial: {scope: string; point: Vec3} | null = null;

    protected start(point: Vec3): void {
        this.initial = {scope: this.scope(), point};
    }

    protected cancel(index: number): void {
        const original = this.initial;
        if (original?.scope === this.scope()) this.points.update(items => items.map((p, i) => i === index ? original.point : p));
        this.initial = null;
    }

    protected move(index: number, change: Vector3Change): void {
        if (!this.editable()) return;
        const point: [number, number, number] = [...this.points()[index]];
        point[change.axis] = Math.fround(change.value);
        this.points.update(items => items.map((p, i) => i === index ? point : p));
    }

    protected insert(index: number): void {
        const points = this.points();
        const midpoint = between(points[index], points[(index + 1) % points.length], 0.5);
        this.points.set([...points.slice(0, index + 1), midpoint, ...points.slice(index + 1)]);
    }

    protected remove(index: number): void {
        this.points.update(points => points.filter((_, i) => i !== index));
    }

    protected reset(): void {
        this.closed.set(false);
        this.smooth.set(false);
        this.points.set(endpoints(this.objects()));
        this.name.set('');
        this.selected.set('');
        this.message.set('');
        this.failure.set('');
    }

    protected reload(): void {
        this.refresh.update(value => value + 1);
        this.selected.set('');
        this.message.set('');
        this.failure.set('');
    }

    protected load(value: NamedPath): void {
        this.name.set(value.name);
        this.points.set(value.points);
        this.closed.set(value.closed);
        this.smooth.set(value.smooth ?? false);
        this.failure.set('');
        this.message.set('Preview updated for the current selection. Apply placement to move objects.');
    }

    private draft(): NamedPath {
        return {version: 1, name: this.name(), points: this.points(), closed: this.closed(), smooth: this.smooth()};
    }

    protected save(remove = false): void {
        const key = this.storage();
        const current = this.library();
        if (!this.editable() || !key || current.error || (remove && !this.saved())) return;
        const name = remove ? this.selected() : this.name().trim();
        const next = current.items.filter(item => item.name !== name);
        if (!remove) next.push(this.draft());
        try {
            storePaths(key, current.items, next);
            this.reload();
            this.selected.set(remove ? '' : name);
            this.message.set(remove ? 'Removed from this project’s local paths.' : 'Saved on this device for this project.');
        } catch (error) {
            this.report(error);
        }
    }

    protected exportJson(): void {
        try {
            this.transfer.set(exportPath(this.draft()));
            this.failure.set('');
            this.message.set('Path JSON is ready to copy or download.');
        } catch (error) {
            this.report(error);
        }
    }

    protected download(): void {
        try {
            const content = exportPath(importPath(this.transfer()));
            const link = document.createElement('a');
            link.download = 'placement.path.json';
            link.href = URL.createObjectURL(new Blob([content], {type: 'application/json'}));
            try { link.click(); } finally { setTimeout(() => URL.revokeObjectURL(link.href), 1000); }
        } catch (error) {
            this.report(error);
        }
    }

    protected importJson(): void {
        try {
            this.load(importPath(this.transfer()));
            this.selected.set('');
        } catch (error) {
            this.report(error);
        }
    }

    protected async readFile(input: HTMLInputElement): Promise<void> {
        const file = input.files?.[0];
        if (!file) return;
        input.value = '';
        const identity = this.identity();
        const serial = ++this.readSerial;
        const current = () => !this.destroy.destroyed && this.editable() && serial === this.readSerial && this.identity() === identity;
        try {
            if (file.size > PATH_BYTES) throw new Error('Choose a path JSON file up to 16 KiB.');
            const text = await file.text();
            if (!current()) return;
            this.transfer.set(exportPath(importPath(text)));
            this.failure.set('');
            this.message.set('Review the file and choose Import to preview.');
        } catch (error) {
            if (current()) this.report(error);
        }
    }

    private report(error: unknown): void {
        this.message.set('');
        this.failure.set(error instanceof Error ? error.message : 'Could not transfer path data.');
    }

    protected apply(): void {
        const plan = this.plan();
        if (!this.editable() || this.problem() || !plan || !this.changed()) return;
        this.applied.emit(this.objects().map(({key}, i) => ({key, position: plan.positions[i]})));
    }
}
