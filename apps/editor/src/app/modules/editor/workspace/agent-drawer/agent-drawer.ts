import {Component, ElementRef, inject, output, viewChild} from '@angular/core';
import {ProjectPlan, type PlanRequest} from './project-plan';
import {EditorPane} from '../../../../shared/components/pane/pane';
import {EditorAgentConversation} from './agent-conversation';
import {McpAccess} from './mcp-access';
import {AgentSelectionContextService} from './agent-selection-context';
import {AgentDrawerService} from './agent-drawer.service';
import type {AgentAssetTarget} from './agent-task.models';

import type {FoliageReview} from '../../../../core/editor/world-authoring.models';

@Component({
    selector: 'editor-agent-drawer',
    imports: [EditorPane, EditorAgentConversation, McpAccess, ProjectPlan],
    templateUrl: './agent-drawer.html',
    styleUrl: './agent-drawer.scss',
})
export class AgentDrawer {
    readonly planRequested = output<PlanRequest>();
    private readonly plan = viewChild(ProjectPlan);
    openPlan(): void { this.plan()?.open(); }
    protected readonly session = inject(AgentDrawerService);
    protected readonly selection = inject(AgentSelectionContextService);
    private readonly content = viewChild<ElementRef<HTMLElement>>('content');

    private readonly conversation = viewChild(EditorAgentConversation);

    focus(): void {
        if (!this.conversation()?.focus()) this.content()?.nativeElement.focus({preventScroll: true});
    }

    requestAboutAsset(asset: AgentAssetTarget): void {
        this.session.setAsset(asset);
        this.focus();
    }

    reviewFoliage(review: FoliageReview): void {
        void this.conversation()?.reviewFoliage(review);
    }

    requestAboutSelection(): void {
        this.session.setAsset(null);
        this.selection.followSelection();
        this.focus();
    }
}
