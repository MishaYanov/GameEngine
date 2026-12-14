import {Component, computed, inject} from '@angular/core';
import {WorldSession} from './world-session';
import {WorldActions} from './world-actions';

@Component({
    selector: 'editor-world-review',
    templateUrl: './world-review.html',
    styleUrl: './world-controls.scss',
})
export class WorldReviewPanel {
    protected readonly state = inject(WorldSession);
    protected readonly actions = inject(WorldActions);
    protected readonly names = computed(() => new Map(this.state.recipe().layers.map(l => [l.id, l.name])));
    protected select(index: number): void {
        const item = this.actions.review()?.placements[index];
        if (item) this.state.selectPlacement(item);
    }
}
