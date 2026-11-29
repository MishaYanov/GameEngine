import {Component, ElementRef, inject, viewChild} from '@angular/core';
import {EditorPane} from '../../../../shared/components/pane/pane';
import {EditorAgentConversation} from './agent-conversation';
import {McpAccess} from './mcp-access';
import {AgentSelectionContextService} from './agent-selection-context';
import {AgentDrawerService} from './agent-drawer.service';
import type {AgentAssetTarget} from './agent-task.models';

@Component({
    selector: 'editor-agent-drawer',
    imports: [EditorPane, EditorAgentConversation, McpAccess],
    templateUrl: './agent-drawer.html',
    styleUrl: './agent-drawer.scss',
})
export class AgentDrawer {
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

    requestAboutSelection(): void {
        this.session.setAsset(null);
        this.selection.followSelection();
        this.focus();
    }
}
