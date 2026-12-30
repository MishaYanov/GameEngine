import {Component, computed, input, linkedSignal, output, signal, untracked} from '@angular/core';
import type {SceneEntity, Vec3} from '../../../../core/editor/editor.models';
import {Vector3Field, type Vector3Change} from '../../../../shared/components/vector3-field/vector3-field';
import {between, diagram, distribute, endpoints, pathSelectionProblem, type PathPlacement} from './path-placement';

@Component({
    selector: 'editor-path-inspector',
    imports: [Vector3Field],
    templateUrl: './path-inspector.html',
    styleUrl: './path-inspector.scss',
})
export class PathInspector {
    readonly objects = input.required<readonly SceneEntity[]>();
    readonly context = input.required<string>();
    readonly editable = input(false);
    readonly applied = output<readonly PathPlacement[]>();
    protected readonly open = signal(false);
    protected readonly side = signal(false);
    protected readonly problem = computed(() => pathSelectionProblem(this.objects()));
    private readonly scope = computed(() => JSON.stringify([
        this.context(), this.objects().map(object => [object.key, object.parent]),
    ]));
    protected readonly points = linkedSignal({source: this.scope, computation: () => endpoints(untracked(this.objects))});
    protected readonly closed = linkedSignal({source: this.scope, computation: () => false});
    protected readonly plan = computed(() => distribute(this.points(), this.closed(), this.objects().length));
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
        this.points.set(endpoints(this.objects()));
    }

    protected apply(): void {
        const plan = this.plan();
        if (!this.editable() || this.problem() || !plan || !this.changed()) return;
        this.applied.emit(this.objects().map(({key}, i) => ({key, position: plan.positions[i]})));
    }
}
