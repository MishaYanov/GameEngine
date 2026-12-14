import {Component, computed, DestroyRef, effect, inject, input, linkedSignal, Service, untracked} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';

export interface CheckReport {
    id?: string;
    state: 'not_run' | 'running' | 'passed' | 'failed' | 'stale' | 'cancelled' | 'error';
    error?: string;
    evidence?: {fixed_hz: number; ticks: number; checks: {id: string; name: string; passed: boolean; detail: string; fix?: string}[]};
}

/** Keep evidence across drawer switches, but never across project or scene edits. */
@Service()
export class GameplayRunner {
    private readonly editor = inject(EditorService);
    private readonly destroy = inject(DestroyRef);
    private serial = 0;
    private readonly scope = computed(() => {
        const scene = this.editor.snapshot();
        return [this.editor.workspaceGeneration(), scene?.active_scene_id, scene?.revision,
            this.editor.assetCatalogVersion?.(), scene?.mode].join('/');
    });
    readonly auto = linkedSignal({source: this.editor.workspaceGeneration, computation: () => false});
    readonly result = linkedSignal({source: this.scope, computation: (): CheckReport | null => null});
    private readonly running = linkedSignal({source: this.scope, computation: () => false});
    readonly busy = this.running.asReadonly();

    constructor() {
        let last = this.editor.builderApplied?.() ?? 0;
        effect(() => {
            const version = this.editor.builderApplied?.() ?? 0;
            if (last === version) return;
            last = version;
            if (this.auto()) untracked(() => void this.run());
        });
    }

    async run(): Promise<void> {
        const serial = ++this.serial;
        const scope = this.scope();
        const current = () => !this.destroy.destroyed && serial === this.serial && this.scope() === scope;
        this.running.set(true);
        this.result.set({state:'running'});
        try {
            let report = await this.editor.gameBuilder<CheckReport>('run_checks', {});
            while (current() && report.state === 'running' && report.id) {
                this.result.set(report);
                await new Promise<void>(resolve => setTimeout(resolve, 120));
                if (!current()) return;
                report = await this.editor.gameBuilder<CheckReport>('poll_checks', {id:report.id});
            }
            if (current()) this.result.set(report);
        } catch (error) {
            if (current()) this.result.set({state:'error', error: String(error)});
        } finally {
            if (serial === this.serial) this.running.set(false);
        }
    }

    async cancel(): Promise<void> {
        const id = this.result()?.id;
        if (!id) return;
        const scope = this.scope();
        const serial = ++this.serial;
        try {
            await this.editor.gameBuilder('cancel_checks',{id});
            if (scope === this.scope() && serial === this.serial) this.result.set({state:'cancelled'});
        } catch (error) {
            if (scope === this.scope() && serial === this.serial) this.result.set({state:'error',error:String(error)});
        } finally {
            if (serial === this.serial) this.running.set(false);
        }
    }
}

@Component({
    selector: 'editor-gameplay-checks',
    template: `
        <div class="row">
            <button type="button" [disabled]="blocked() || runner.busy()" (click)="runner.run()">Run gameplay checks</button>
            @if (runner.busy()) {
                <button type="button" [disabled]="!runner.result()?.id" (click)="runner.cancel()">Cancel checks</button>
            }
        </div>
        <label><input type="checkbox" #auto [checked]="runner.auto()" (change)="runner.auto.set(auto.checked)"/> Check after each builder edit</label>
        <small>Runs project gameplay on a copy of the active scene. Tests forward movement and jump using project keys.</small>
        @if (runner.result(); as result) {
            <p role="status">Gameplay checks · {{ result.state }}</p>
            @if (result.error) { <p role="alert">{{ result.error }}</p> }
            @if (result.evidence; as report) {
                @for (item of report.checks; track item.name) {
                    <div class="check" [class.failed]="!item.passed">
                        <strong>{{item.passed ? 'Pass' : 'Review'}} · {{item.name}}</strong>
                        <span>{{item.detail}}</span>
                        @if (!item.passed && item.fix) { <small>{{item.fix}}</small> }
                    </div>
                }
                <small>{{report.ticks}} ticks at {{report.fixed_hz}} Hz · active scene only</small>
            }
        }
    `,
    styles: [`
        :host {display:grid;gap:6px;min-width:0;padding:8px 0;border-block-end:1px solid var(--color-border)}
        .row,label {display:flex;align-items:center;gap:5px;flex-wrap:wrap}
        .check {display:grid;gap:2px;color:var(--color-text)}
        .failed strong,[role=alert] {color:var(--color-warning)}
        span,small {color:var(--color-text-secondary);overflow-wrap:anywhere}
        p {margin:0}
    `],
})
export class GameplayChecks {
    protected readonly runner = inject(GameplayRunner);
    readonly blocked = input(false);
}
