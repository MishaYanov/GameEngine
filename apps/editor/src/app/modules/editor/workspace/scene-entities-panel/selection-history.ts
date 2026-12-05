import {computed, signal} from '@angular/core';
import type {EntityKey} from '../../../../core/editor/editor.models';

type Selection = readonly EntityKey[];
const same = (a: Selection, b: Selection) => a.length === b.length && a.every((key, i) => key === b[i]);

/** Only advance after the editor accepts a selection. Removed objects cannot be recalled. */
export class SelectionHistory {
    private readonly entries = signal<Selection[]>([]);
    private readonly index = signal(-1);
    private requested: Selection | undefined;
    readonly previous = computed(() => this.entries()[this.index() - 1]);
    readonly next = computed(() => this.entries()[this.index() + 1]);

    clear(): void {
        this.entries.set([]);
        this.index.set(-1);
        this.requested = undefined;
    }

    record(selection: Selection, live: ReadonlyMap<EntityKey, unknown>): void {
        const exists = (keys: Selection) => keys.every(key => live.has(key));
        const previous = this.entries();
        const entries = previous.filter(exists);
        const index = previous.slice(0, this.index() + 1).filter(exists).length - 1;
        if (entries.length !== previous.length) {
            this.entries.set(entries);
            this.index.set(index);
        }
        if (!selection.length || !exists(selection) || same(entries[index] ?? [], selection)) return;
        const requested = this.requested;
        this.requested = undefined;
        if (requested && same(requested, selection) && entries.includes(requested)) {
            this.index.set(entries.indexOf(requested));
            return;
        }
        const next = [...entries.slice(0, index + 1), [...selection]].slice(-64);
        this.entries.set(next);
        this.index.set(next.length - 1);
    }

    request(direction: 'previous' | 'next'): Selection | undefined {
        this.requested = this[direction]();
        return this.requested;
    }
}
