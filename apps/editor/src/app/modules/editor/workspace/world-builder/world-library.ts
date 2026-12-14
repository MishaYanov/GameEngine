import {Component, computed, inject, signal} from '@angular/core';
import {WorldSession} from './world-session';
import {WorldActions} from './world-actions';

@Component({
    selector: 'editor-world-library',
    templateUrl: './world-library.html',
    styleUrl: './world-controls.scss',
})
export class WorldLibrary {
    protected readonly state = inject(WorldSession);
    protected readonly actions = inject(WorldActions);
    protected readonly query = signal('');
    protected readonly results = computed(() => {
        const query = this.query().trim().toLowerCase();
        return this.actions.library().worlds.filter(item =>
            [item.name, item.description, ...item.tags].join(' ').toLowerCase().includes(query));
    });
    protected readonly sketches = computed(() => this.actions.layouts().filter(layout => layout.preset === 'sketch'));
    protected metadata(data: {description?: string; tags?: string}): void {
        const draft = this.state.draft();
        if (draft) this.state.history().replace({...draft, ...data});
    }
}
