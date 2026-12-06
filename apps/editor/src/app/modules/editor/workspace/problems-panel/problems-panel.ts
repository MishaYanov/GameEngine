import {Component, computed, DestroyRef, inject, input, linkedSignal, model, output, signal} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {SceneScan} from '../../../../core/editor/editor.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {EditorDialog} from '../../../../shared/components/dialog/dialog';
import type {SceneReferenceLocation} from '../find-usages/scene-references';

export type ProblemLocation = SceneReferenceLocation | { readonly kind: 'build' };

export interface EditorProblem {
    readonly id: string;
    readonly group: 'Scene References' | 'Build' | SceneScan['findings'][number]['group'];
    readonly scan?: boolean;
    readonly label: string;
    readonly detail: string;
    readonly location: ProblemLocation;
    readonly field?: string;
}

@Component({
    selector: 'editor-problems-panel',
    imports: [EditorDialog],
    templateUrl: './problems-panel.html',
    styleUrl: './problems-panel.scss',
})
export class ProblemsPanel {
    readonly open = model(false);
    readonly problems = input<readonly EditorProblem[]>([]);
    readonly available = input(false);
    readonly closedPanel = output<void>();
    readonly revealRequested = output<EditorProblem>();
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly lifetime = inject(DestroyRef);
    protected readonly filter = signal('');
    protected readonly query = signal('');
    protected readonly page = signal(0);
    protected readonly pageSize = 40;
    private readonly context = computed(() => {
        const state = this.viewport.state();
        const scene = this.editor.snapshot();
        if (!state?.workspace_generation || scene?.mode !== 'edit' || scene.transaction != null) return null;
        return JSON.stringify([state.workspace_generation, scene.active_scene_id, scene.scene_revision,
            state.hidden_meshes, state.isolated_roots, this.editor.assetCatalogVersion()]);
    });
    private readonly scanRequest = linkedSignal({source: this.context, computation: (): symbol | null => null});
    protected readonly busy = computed(() => this.scanRequest() !== null);
    protected readonly failure = linkedSignal({source: this.context, computation: () => ''});
    protected readonly canScan = computed(() => this.available() && !!this.context() && !this.busy());
    private readonly last = signal<{context: string; report: SceneScan} | null>(null);
    protected readonly report = computed(() => {
        const last = this.last();
        return last && last.context === this.context() ? last.report : null;
    });
    protected readonly stale = computed(() => !!this.last() && !this.report());
    private readonly findings = computed<readonly EditorProblem[]>(() => {
        const report = this.report();
        if (!report) return [];
        const names = new Map(this.editor.document()?.entities.map(entity => [entity.key, entity.name]));
        return report.findings.map(({key, group, detail}, index) => ({
            id: 'scan-' + index, group, detail, label: (names.get(key) || key) + ' · ' + key,
            location: {kind: 'entity', key}, scan: true,
        }));
    });
    private readonly all = computed(() => [...this.problems(), ...this.findings()]);
    protected readonly counts = computed(() => {
        const counts = new Map<string, number>();
        for (const problem of this.all()) counts.set(problem.group, (counts.get(problem.group) ?? 0) + 1);
        return [...counts];
    });
    protected readonly filtered = computed(() => {
        const query = this.query().trim().toLowerCase();
        return this.all().filter(item => (!this.filter() || item.group === this.filter()) &&
            (!query || (item.label + ' ' + item.detail).toLowerCase().includes(query)));
    });
    protected readonly pageCount = computed(() => Math.max(1, Math.ceil(this.filtered().length / this.pageSize)));
    protected readonly current = computed(() => Math.min(this.page(), this.pageCount() - 1));
    protected readonly groups = computed(() => {
        const groups: Map<EditorProblem['group'], EditorProblem[]> = new Map();
        const start = this.current() * this.pageSize;
        for (const problem of this.filtered().slice(start, start + this.pageSize)) {
            const entries = groups.get(problem.group);
            if (entries) entries.push(problem);
            else groups.set(problem.group, [problem]);
        }
        return [...groups];
    });
    protected readonly config = {width: '44rem', height: '35rem'};
    private pending: EditorProblem | null = null;

    protected async scan(): Promise<void> {
        const context = this.context();
        const generation = this.viewport.state()?.workspace_generation;
        const snapshot = this.editor.snapshot();
        if (!context || !generation || !snapshot || !this.canScan()) return;
        const request = Symbol();
        this.scanRequest.set(request);
        const current = () => !this.lifetime.destroyed && this.scanRequest() === request;
        this.failure.set('');
        this.filter.set('');
        this.query.set('');
        this.page.set(0);
        this.last.set(null);
        try {
            const report = await this.editor.scanScene(generation, snapshot.scene_revision);
            if (!current()) return;
            if (report.generation !== generation || report.scene_revision !== snapshot.scene_revision) {
                throw new Error('The scene changed. Scan again.');
            }
            this.last.set({context, report});
        } catch (error) {
            if (current()) this.failure.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.scanRequest.set(null);
        }
    }

    protected reveal(problem: EditorProblem): void {
        if (!this.available() || !this.open()) return;
        this.pending = problem;
        this.open.set(false);
    }

    protected closed(): void {
        const pending = this.pending;
        this.pending = null;
        const current = pending && this.available() ? this.all().find(problem => problem.id === pending.id) : null;
        this.closedPanel.emit();
        if (current && current === pending) this.revealRequested.emit(current);
    }
}
