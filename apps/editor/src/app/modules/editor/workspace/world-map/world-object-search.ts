import {Component, computed, ElementRef, inject, input, output, signal, viewChild} from '@angular/core';
import {EditorService} from '../../../../core/editor/editor.service';
import type {ProjectObjectHit} from '../../../../core/editor/world-authoring.models';
import {EditorIcon} from '../../../../shared/icons/editor-icon';

@Component({
    selector: 'editor-world-object-search',
    imports: [EditorIcon],
    templateUrl: './world-object-search.html',
    styleUrl: './world-object-search.scss',
})
export class WorldObjectSearch {
    readonly available = input(false);
    readonly revealError = input<string | null>(null);
    readonly revealRequested = output<{ readonly hit: ProjectObjectHit; readonly ask: boolean }>();
    protected readonly query = signal('');
    protected readonly error = signal<string | null>(null);
    private readonly editor = inject(EditorService);
    private readonly field = viewChild<ElementRef<HTMLInputElement>>('searchInput');
    private readonly requestGeneration = signal<number | null>(null);
    protected readonly searching = computed(() => this.requestGeneration() === this.editor.workspaceGeneration());
    private readonly matches = signal<{
        readonly generation: number;
        readonly hits: readonly ProjectObjectHit[]
    } | null>(null);
    protected readonly results = computed(() => {
        const result = this.matches();
        return result?.generation === this.editor.workspaceGeneration() ? result.hits : null;
    });
    private requestId = 0;

    focus(): void {
        this.field()?.nativeElement.focus();
    }

    protected change(query: string): void {
        this.requestId++;
        this.query.set(query);
        this.requestGeneration.set(null);
        this.error.set(null);
        this.matches.set(null);
    }

    protected async search(event: SubmitEvent): Promise<void> {
        event.preventDefault();
        const query = this.query().trim();
        if (!query || !this.available() || this.searching()) return;
        const id = ++this.requestId;
        const generation = this.editor.workspaceGeneration();
        const current = () => this.requestId === id && this.editor.workspaceGeneration() === generation;
        this.requestGeneration.set(generation);
        this.error.set(null);
        this.matches.set(null);
        try {
            const result = await this.editor.searchProjectObjects(query);
            if (current()) this.matches.set({generation, hits: result.hits});
        } catch (error) {
            if (current()) this.error.set(error instanceof Error ? error.message : String(error));
        } finally {
            if (current()) this.requestGeneration.set(null);
        }
    }

    protected reveal(hit: ProjectObjectHit, ask = false): void {
        if (this.available() && this.results()?.includes(hit)) this.revealRequested.emit({hit, ask});
    }
}
