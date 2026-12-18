import { Component, computed, DestroyRef, effect, inject, input, signal } from '@angular/core';
import { EditorService } from '../../../../core/editor/editor.service';
import { ViewportEditorService } from '../../../../core/editor/viewport-editor.service';
import {
	runtimeHandleKey,
	type RuntimeInspection,
} from '../../../../core/editor/runtime-inspection';
import {PlayTransformReview} from './play-transform-review';
import {GameplayMonitor} from './gameplay-monitor';
import {AnimatorWorkspaceService} from '../animator/animator-workspace.service';
import {ControlGraphOutputView} from '../control-graph/control-graph-output';
import { Drawer } from '../../../../shared/components/drawer/drawer';
import { EditorPane } from '../../../../shared/components/pane/pane';
import type { DrawerSettings } from '../../../../shared/components/drawer/drawer-settings';
import type { Config } from '../../../../shared/models/config.model';

@Component({
	selector: 'editor-runtime-inspector',
	imports: [Drawer, EditorPane, ControlGraphOutputView, PlayTransformReview, GameplayMonitor],
	templateUrl: './runtime-inspector.html',
	styleUrl: './runtime-inspector.scss',
})
export class RuntimeInspector {
	readonly opening = input(false);
	readonly drawerSide = input<'left' | 'right'>('right');
    readonly drawerMaxWidth = input('45%');
	private readonly editor = inject(EditorService);
	private readonly viewport = inject(ViewportEditorService);
	protected readonly gameplayRun = computed(() =>
		this.editor.capabilities()?.gameplay_modules?.some(item => item.id === 'project') &&
		this.editor.snapshot()?.project.gameplay_module === 'project'
			? this.viewport.gameStatus()?.run_id : null);
	private readonly animatorWorkspace = inject(AnimatorWorkspaceService, {optional: true});
	protected readonly drawerConfig: Config<DrawerSettings> = {
		width: '22rem',
		minWidth: '14rem',
		maxWidth: '45%',
	};
	protected readonly handleKey = runtimeHandleKey;
	protected readonly pageSize = 32;
	protected readonly offset = signal(0);
	protected readonly selected = signal<string | null>(null);
	protected readonly result = signal<RuntimeInspection | null>(null);
	protected readonly error = signal<string | null>(null);
	protected readonly pending = signal(false);
	protected readonly following = signal(false);
	protected readonly entity = computed(
		() =>
			this.result()?.entities.find(
				(entity) => runtimeHandleKey(entity.handle) === this.selected(),
			) ?? null,
	);
	protected readonly available = computed(
		() => !!this.context() && !this.opening() && !this.pending(),
	);
	protected readonly pageEnd = computed(
		() => this.offset() + (this.result()?.entities.length ?? 0),
	);
	protected readonly motion = computed(
		() =>
			this.result()?.character_motion?.find(
				(item) => runtimeHandleKey(item.entity) === this.selected(),
			) ?? null,
	);
	protected readonly animation = computed(
		() =>
			this.result()?.animations?.find(
				(item) => runtimeHandleKey(item.entity) === this.selected(),
			) ?? null,
	);
	protected readonly animator = computed(
		() => this.result()?.animators?.find(item => runtimeHandleKey(item.entity) === this.selected()) ?? null,
	);
	protected readonly animatorLabels = computed(() => {
		const runtime = this.animator();
		const document = this.animatorWorkspace?.document();
		if (!runtime) return null;
		const snapshot = document ? this.editor.snapshot() : null;
		const saved = document && snapshot && snapshot.active_scene_id === this.result()?.scene_id &&
			snapshot.document.entities.some(entity => entity.key === runtime.entity.key &&
				entity.animator?.id === runtime.component_id && entity.animator.settings.asset_id === document.asset.id)
			? document.graph : null;
		const label = (id: string) => saved?.states.find(state => state.id === id)?.name ?? id;
		const transition = saved?.transitions.find(edge => edge.id === runtime.transition);
		return {
			state: label(runtime.state_id),
			transition: transition ? `${label(transition.from)} → ${label(transition.to)}` : runtime.transition,
		};
	});
	private readonly controlsScope = signal<{context: string; selection: string | null} | null>(null);
    private selectionChange = 0;
    protected readonly activeControls = computed(() => {
        const page = this.result();
        const status = this.viewport.gameStatus();
        const controls = page?.control_graph;
        if (!controls || !status || page.run_id !== status.run_id || page.play_session_id !== status.play_session_id ||
            page.scene_id !== status.scene_id || this.controlsScope()?.context !== this.context() ||
            this.controlsScope()?.selection !== this.selected()) return null;
        return runtimeHandleKey(controls.actor) === this.selected() ? controls : null;
    });
	private readonly context = computed(() => {
		const status = this.viewport.gameStatus();
		if (!status) return null;
		return JSON.stringify([
			this.editor.workspaceGeneration(),
			status.play_session_id,
			status.run_id,
			status.scene_id,
		]);
	});
	private request = 0;
	private destroyed = false;

	constructor() {
		effect(() => {
			this.context();
			this.request++;
			this.offset.set(0);
			this.selected.set(null);
			this.controlsScope.set(null);
			this.result.set(null);
			this.error.set(null);
			this.pending.set(false);
			this.following.set(false);
		});
		effect(cleanup => {
			if (!this.following() || !this.context()) return;
			const timer = setInterval(() => void this.refresh(), 500);
			cleanup(() => clearInterval(timer));
		});
		inject(DestroyRef).onDestroy(() => {
			this.destroyed = true;
			this.request++;
		});
	}

    observationTarget(): string | null {
        const page = this.result();
        const status = this.viewport.gameStatus();
        if (!page || !status || page.play_session_id !== status.play_session_id ||
            page.scene_id !== status.scene_id || page.run_id !== status.run_id) return null;
        return this.entity()?.handle.key ?? null;
    }

	protected selectEntity(key: string): void {
        if (key === this.selected()) return;
        this.selected.set(key);
        this.selectionChange++;
        this.controlsScope.set(null);
    }

	protected async refresh(offset = this.offset()): Promise<void> {
		const context = this.context();
		const status = this.viewport.gameStatus();
		if (!context || !status || !this.available()) return;
        const selectionChange = this.selectionChange;
		const request = ++this.request;
		const current = () => !this.destroyed && this.context() === context && this.request === request;
		this.pending.set(true);
		this.error.set(null);
		try {
			const result = await this.editor.inspectRuntime(offset, this.pageSize);
			if (
				!current() ||
				result.play_session_id !== status.play_session_id ||
				result.run_id !== status.run_id ||
				result.scene_id !== status.scene_id
			)
				return;
			this.offset.set(offset);
			this.result.set(result);
			if (!result.entities.some((entity) => runtimeHandleKey(entity.handle) === this.selected())) {
				this.selected.set(result.entities[0] ? runtimeHandleKey(result.entities[0].handle) : null);
			}
            this.controlsScope.set(selectionChange === this.selectionChange ? {context, selection: this.selected()} : null);
		} catch (error) {
			if (current()) {
				this.error.set(error instanceof Error ? error.message : String(error));
				this.following.set(false);
			}
		} finally {
			if (current()) this.pending.set(false);
		}
	}
}
