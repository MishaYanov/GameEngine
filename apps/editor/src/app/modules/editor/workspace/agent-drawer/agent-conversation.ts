import {Component, computed, type ElementRef, inject, signal, viewChild} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {Vec3} from '../../../../core/editor/editor.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {type AgentAnswerAction, AgentAnswerActions} from './agent-answer-actions';
import {type AgentAnswer, AgentDrawerService} from './agent-drawer.service';
import {AgentChangeReview} from './agent-change-review';
import {
    type AgentIntent,
    compileAgentPrompt,
    formatScenePoint,
    MAX_AGENT_PROMPT,
    MAX_BRIEF_FIELD,
    readSuggestedSceneEdit,
} from './agent-task.models';
import {AgentSelectionContextService} from './agent-selection-context';

import type {FoliageReview} from '../../../../core/editor/world-authoring.models';

@Component({
    selector: 'editor-agent-conversation',
    imports: [AgentChangeReview],
    templateUrl: './agent-conversation.html',
    styleUrl: './agent-conversation.scss',
})
export class EditorAgentConversation {
    protected readonly session = inject(AgentDrawerService);
    protected readonly navigation = inject(AgentAnswerActions);
    protected readonly retry = signal<AgentAnswerAction | null>(null);
    private readonly selection = inject(AgentSelectionContextService);
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly promptInput = viewChild<ElementRef<HTMLTextAreaElement>>('promptInput');
    private readonly changeReview = viewChild(AgentChangeReview);
    protected readonly question = this.session.question;
    protected readonly intent = signal<AgentIntent>('explain');
    protected readonly briefLimit = MAX_BRIEF_FIELD;
    protected readonly pointLabel = formatScenePoint;
    protected readonly rotationLabel = ([x, y, z]: Vec3): string =>
        formatScenePoint([x * 180 / Math.PI, y * 180 / Math.PI, z * 180 / Math.PI]);
    protected readonly spanLength = computed(() => {
        const [a, b] = this.session.markedPoints();
        return a && b ? Math.hypot(b[0] - a[0], b[1] - a[1], b[2] - a[2]).toFixed(2) : null;
    });
    protected readonly receipt = signal<{generation: number; count: number} | null>(null);
    protected readonly latestChange = computed(() => {
        const receipt = this.receipt();
        return receipt?.generation === this.editor.workspaceGeneration() ? receipt.count : null;
    });
    protected readonly workTarget = computed(() => this.session.asset() ? null : this.selection.context());
    private readonly fullPrompt = computed(() => compileAgentPrompt(
        this.question(), this.session.task().brief, this.session.asset(), this.session.playMoment(), this.session.markedPoints(), this.intent(),
    ));
    protected readonly promptFits = computed(() => [...this.fullPrompt()].length <= MAX_AGENT_PROMPT);
    protected readonly componentId = signal('');
    protected readonly componentIds = this.selection.componentIds;
    protected readonly nativeReady = computed(() => this.editor.nativeAvailable &&
        this.editor.snapshot()?.mode === 'edit' && this.viewport.state()?.workspace_generation != null);
    protected readonly canSubmit = computed(() => this.nativeReady() && !this.session.running() &&
        this.question().trim().length > 0 && this.promptFits() &&
        (!!this.session.asset() || !this.selection.pinned() || !!this.selection.context()));

    protected async open(action: AgentAnswerAction, refresh = false): Promise<void> {
        const opened = await this.navigation.run(action, refresh);
        this.retry.set(!opened && this.navigation.notice() ? action : null);
    }

    focus(): boolean {
        const input = this.promptInput()?.nativeElement;
        if (!input) return false;
        input.focus({preventScroll: true});
        return true;
    }

    protected setIntent(intent: string): void {
        if (intent === 'explain' || intent === 'plan' || intent === 'diagnose' || intent === 'suggest_edit') this.intent.set(intent);
    }

    protected suggestedEdit(answer: AgentAnswer): string | null {
        return answer.intent === 'suggest_edit' && answer.status === 'completed' ? readSuggestedSceneEdit(answer.text) : null;
    }

    protected suggestionIsCurrent(answer: AgentAnswer): boolean {
        const snapshot = this.editor.snapshot();
        return this.nativeReady() && snapshot?.revision === answer.requestScope.revision &&
            snapshot.active_scene_id === answer.requestScope.sceneId;
    }

    protected async reviewSuggestion(answer: AgentAnswer, proposal: string): Promise<void> {
        if (this.suggestionIsCurrent(answer)) await this.changeReview()?.prepareRequest(proposal, answer.selection);
    }

    async reviewFoliage(review: FoliageReview): Promise<void> {
        await this.changeReview()?.prepareFoliageReview(review);
    }

    protected async draft(): Promise<void> {
        if (this.nativeReady()) await this.changeReview()?.prepareRequest(this.question() || this.session.task().brief.goal);
    }

    protected updateCheck(value: string): void {
        if (value === 'unrun' || value === 'passed' || value === 'failed') this.session.setCheck(value);
    }

    protected recordApply(changed: number): void {
        this.receipt.set({generation: this.editor.workspaceGeneration(), count: changed});
        this.session.setCheck('unrun');
    }

    protected explainFailedCheck(): void {
        const check = this.session.task().brief.doneWhen.trim();
        if (!check) return;
        this.session.setQuestion('Help me diagnose why this Play check failed: ' + check);
        this.focus();
    }

    protected async copyHandoff(): Promise<void> {
        const {brief, check} = this.session.task();
        const target = this.workTarget();
        const scope = this.session.asset()?.path ?? target?.breadcrumb ?? target?.label ?? 'Current scene';
        const status = {passed: 'Passed in manual Play check', failed: 'Failed in manual Play check', unrun: 'Not yet checked'}[check];
        const lines = [
            'Goal: ' + brief.goal, 'Target: ' + scope, 'Keep: ' + brief.keep,
            'Done when: ' + brief.doneWhen, 'Play: ' + status,
        ];
        const playMoment = this.session.playMoment();
        if (playMoment) lines.push('Observed: ' + playMoment);
        try {
            await navigator.clipboard.writeText(lines.join('\n'));
            this.session.taskNotice.set('Task handoff copied.');
        } catch {
            this.session.taskNotice.set('Could not copy the task handoff.');
        }
    }

    protected async ask(event: SubmitEvent): Promise<void> {
        event.preventDefault();
        if (!this.canSubmit()) return;
        const question = this.question();
        const attachment = this.session.asset() ? null : this.selection.capture(
            this.componentIds().includes(this.componentId()) ? this.componentId() : undefined,
        );
        if (await this.session.start(question, attachment, this.fullPrompt(), this.intent()) && this.question() === question) {
            this.session.setQuestion('');
        }
    }
}
