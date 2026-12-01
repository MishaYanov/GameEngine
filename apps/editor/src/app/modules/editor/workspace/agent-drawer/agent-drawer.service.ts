import {computed, DestroyRef, effect, inject, Injectable, linkedSignal, signal, untracked} from '@angular/core';
import {invoke} from '@tauri-apps/api/core';
import {listen} from '@tauri-apps/api/event';
import {EditorService} from '../../../../core/editor/editor.service';
import type {Vec3} from '../../../../core/editor/editor.models';
import {ViewportEditorService} from '../../../../core/editor/viewport-editor.service';
import {WORKSPACE_LAYOUT_SCOPE} from '../../../../shared/services/layout-preferences-storage';
import type {AgentSelectionContext} from './agent-selection-context';
import {
    EMPTY_AGENT_BRIEF, MAX_AGENT_PROMPT, MAX_BRIEF_FIELD, readAgentTask,
    type AgentAssetTarget, type AgentCheckStatus, type AgentIntent, type AgentPlayObservation, type AgentTask, type CreationBrief,
} from './agent-task.models';

const STREAM_EVENT = 'editor-agent-session';
const TASK_STORAGE_PREFIX = 'game-engine.editor.agent-task.v1.';
const MAX_ANSWER = 32_768;

export interface AgentReference {
    readonly citation: {
        readonly corpus: 'engine-help' | 'active-project';
        readonly source_id: string;
        readonly relative_path: string;
        readonly heading: string;
        readonly ordinal: number;
        readonly source_revision: string;
        readonly content_hash: string;
    };
    readonly excerpt: string;
}

type FinishStatus = 'completed' | 'retrieval_only' | 'cancelled' | 'error';

export interface AgentObservation {
    readonly name: string;
    readonly entity_key: string;
    readonly transform: {readonly position: Vec3; readonly rotation: Vec3; readonly scale: Vec3};
    readonly components: readonly {
        readonly id: string;
        readonly type_id: string;
        readonly schema_version: number;
        readonly enabled: boolean;
    }[];
    readonly selected_component?: string | null;
}

type StreamEvent = {readonly id: string; readonly workspace_generation: number} & (
    | {readonly type: 'started'}
    | {readonly type: 'sources'; readonly citations: readonly AgentReference[]; readonly observed?: unknown}
    | {readonly type: 'delta'; readonly text: string}
    | {readonly type: 'finished'; readonly status: FinishStatus; readonly message?: string}
);

export interface AgentAnswer {
    readonly id: string;
    readonly question: string;
    readonly selection: AgentSelectionContext | null;
    readonly requestScope: {readonly sceneId: string; readonly revision: number};
    readonly asset: AgentAssetTarget | null;
    readonly intent: AgentIntent;
    readonly text: string;
    readonly references: readonly AgentReference[];
    readonly observed?: AgentObservation;
    readonly status: 'starting' | 'streaming' | FinishStatus;
    readonly message?: string;
}

interface ActiveQuestion {
    readonly id: string;
    readonly scope: number;
    readonly native: number;
    readonly revision: number;
}

@Injectable()
export class AgentDrawerService {
    private readonly editor = inject(EditorService);
    private readonly viewport = inject(ViewportEditorService);
    private readonly destroy = inject(DestroyRef);
    private readonly taskScope = inject(WORKSPACE_LAYOUT_SCOPE, {optional: true});
    readonly playMoment = linkedSignal({
        source: this.editor.workspaceGeneration,
        computation: (): string | null => null,
    });
    private readonly markScope = computed(() => JSON.stringify([
        this.editor.workspaceGeneration(), this.editor.snapshot()?.active_scene_id,
    ]));
    private readonly sceneMarks = linkedSignal({source: this.markScope, computation: (): readonly Vec3[] => []});
    readonly markedPoints = this.sceneMarks.asReadonly();
    private readonly projectDraft = linkedSignal({
        source: this.editor.workspaceGeneration,
        computation: () => ({question: '', asset: null} as {question: string; asset: AgentAssetTarget | null}),
    });
    readonly question = computed(() => this.projectDraft().question);
    readonly asset = computed(() => this.projectDraft().asset);
    readonly task = linkedSignal({
        source: () => [this.editor.workspaceGeneration(), this.taskStorageKey()] as const,
        computation: ([generation, key], previous): AgentTask => {
            if (previous?.source[0] === generation && Object.values(previous.value.brief).some(Boolean)) {
                return previous.value;
            }
            if (key) {
                const stored = this.loadTask(key);
                if (stored) return stored;
            }
            return previous?.source[0] === generation ? previous.value : {brief: EMPTY_AGENT_BRIEF, check: 'unrun'};
        },
    });
    readonly canSaveTask = computed(() => this.taskStorageKey() !== null);
    readonly taskNotice = signal<string | null>(null);
    private readonly history = signal<readonly AgentAnswer[]>([]);
    readonly answers = this.history.asReadonly();
    private readonly active = signal<ActiveQuestion | null>(null);
    readonly running = this.active.asReadonly();
    readonly failure = signal<string | null>(null);
    private ready: Promise<boolean> | null = null;
    private frame: number | null = null;
    private pendingText = '';
    private playCapture = 0;
    private release: (() => void) | null = null;
    private scope = this.editor.workspaceGeneration();

    constructor() {
        effect(() => {
            const scope = this.editor.workspaceGeneration();
            const native = this.viewport.state()?.workspace_generation;
            const request = this.active();
            untracked(() => {
                const changed = this.scope !== scope;
                if (request && (native !== request.native || !this.current(request))) this.stop();
                if (changed) {
                    this.scope = scope;
                    this.failure.set(null);
                    this.taskNotice.set(null);
                    this.history.set([]);
                }
            });
        });
        this.destroy.onDestroy(() => {
            this.stop();
            this.release?.();
        });
    }

    markScenePoint(scope: {workspaceGeneration: number; sceneId: string}, position: Vec3): boolean {
        const snapshot = this.editor.snapshot();
        if (scope.workspaceGeneration !== this.editor.workspaceGeneration() || snapshot?.mode !== 'edit' ||
            snapshot.active_scene_id !== scope.sceneId || !position.every(Number.isFinite)) return false;
        const point: Vec3 = [...position];
        this.sceneMarks.update(points => points.length === 1 ? [points[0], point] : [point]);
        return true;
    }

    clearMarks(): void {
        this.sceneMarks.set([]);
    }

    async observePlay(target: string): Promise<void> {
        const before = this.editor.snapshot();
        const workspace_generation = this.viewport.state()?.workspace_generation;
        const generation = this.editor.workspaceGeneration();
        const query = target.trim();
        if (!before || before.mode !== 'play' || workspace_generation == null || !query || query.length > 120) return;
        const request = ++this.playCapture;
        const current = () => !this.destroy.destroyed && request === this.playCapture &&
            this.editor.workspaceGeneration() === generation && this.viewport.state()?.workspace_generation === workspace_generation;
        this.taskNotice.set('Reading Play state…');
        try {
            const result = await invoke<AgentPlayObservation>('editor_agent_play_observation', {
                request: {workspace_generation, revision: before.revision, query},
            });
            if (!current()) return;
            if (result.targets.length !== 1 || result.truncated) {
                this.taskNotice.set(result.targets.length
                    ? 'More than one object matches. Use its exact object ID.' : 'No Play object matches that target.');
                return;
            }
            const object = result.targets[0];
            this.playMoment.set(
                'Tick ' + result.simulation_tick + ', ' + object.path + ' [' + object.key + '], local XYZ ' +
                object.position.map(value => value.toFixed(2)).join(', '),
            );
            this.taskNotice.set('Play observation attached.');
        } catch (error) {
            if (current()) this.taskNotice.set(agentError(error));
        }
    }

    setQuestion(question: string): void {
        this.projectDraft.update(draft => ({...draft, question: question.slice(0, MAX_AGENT_PROMPT)}));
    }

    setAsset(asset: AgentAssetTarget | null): void {
        this.projectDraft.update(draft => ({...draft, asset: asset ? {...asset} : null}));
    }

    updateBrief(field: keyof CreationBrief, value: string): void {
        const bounded = value.slice(0, MAX_BRIEF_FIELD);
        this.task.update(task => ({
            brief: {...task.brief, [field]: bounded},
            check: field === 'doneWhen' ? 'unrun' : task.check,
        }));
    }

    setCheck(check: AgentCheckStatus): void {
        if (this.task().brief.doneWhen.trim()) this.task.update(task => ({...task, check}));
    }

    saveTask(): void {
        const key = this.taskStorageKey();
        if (!key) return;
        try {
            globalThis.localStorage.setItem(key, JSON.stringify(this.task()));
            this.taskNotice.set('Task saved for this project.');
        } catch {
            this.taskNotice.set('Task storage is unavailable.');
        }
    }

    forgetTask(): void {
        const key = this.taskStorageKey();
        try {
            if (key) globalThis.localStorage.removeItem(key);
            this.task.set({brief: EMPTY_AGENT_BRIEF, check: 'unrun'});
            this.taskNotice.set('Task cleared.');
        } catch {
            this.taskNotice.set('The saved task could not be removed.');
        }
    }

    private taskStorageKey(): string | null {
        const scope = this.taskScope?.();
        return typeof scope === 'string' && /^[0-9a-f]{64}$/.test(scope) ? TASK_STORAGE_PREFIX + scope : null;
    }

    private loadTask(key: string): AgentTask | null {
        try {
            const value = globalThis.localStorage.getItem(key);
            return value ? readAgentTask(JSON.parse(value) as unknown) : null;
        } catch {
            return null;
        }
    }

    async start(
        question: string, selection: AgentSelectionContext | null, fullPrompt = question, intent: AgentIntent = 'explain',
    ): Promise<boolean> {
        const query = question.trim();
        const prompt = fullPrompt.trim();
        const snapshot = this.editor.snapshot();
        const native = this.viewport.state()?.workspace_generation;
        const scope = this.editor.workspaceGeneration();
        if (!this.editor.nativeAvailable || !snapshot || native === undefined || native === null || this.active() ||
            this.destroy.destroyed || !query || [...query].length > MAX_AGENT_PROMPT ||
            !prompt || [...prompt].length > MAX_AGENT_PROMPT) return false;
        if (selection && (selection.subject.scope.workspaceGeneration !== scope ||
            selection.subject.scope.nativeGeneration !== native ||
            selection.subject.scope.revision !== snapshot.revision)) {
            this.failure.set('The selection changed. Refresh the selection and ask again.');
            return false;
        }

        const request: ActiveQuestion = {id: crypto.randomUUID(), scope, native, revision: snapshot.revision};
        const captured = selection ? structuredClone(selection) : null;
        this.failure.set(null);
        this.active.set(request);
        this.history.update(history => [...history.slice(-11), {
            id: request.id, status: 'starting', selection: captured, question: query, text: '', references: [],
            requestScope: {sceneId: snapshot.active_scene_id, revision: snapshot.revision},
            asset: this.asset(), intent,
        }]);
        try {
            if (!await this.connect()) throw new Error('The native Agent event stream could not be opened.');
            if (this.active() !== request || !this.current(request)) return false;
            await invoke<void>('editor_agent_session_start', {request: {
                id: request.id, question: prompt, retrieval_query: query, workspace_generation: native, revision: request.revision,
                ...(captured ? {selection: {address: captured.subject.address,
                    content_revision: captured.subject.contentRevision,
                    ...(captured.componentId ? {component_id: captured.componentId} : {})}} : {}),
            }});
            return this.current(request);
        } catch (error) {
            if (this.active() === request && this.current(request)) {
                this.finish(request, 'error', agentError(error));
            }
            return false;
        }
    }

    stop(): void {
        const request = this.active();
        if (!request) return;
        this.finish(request, 'cancelled');
        void invoke('editor_agent_session_stop', {request: {
            id: request.id, workspace_generation: request.native,
        }}).catch(() => undefined);
    }

    private connect(): Promise<boolean> {
        return this.ready ??= listen<StreamEvent>(STREAM_EVENT, ({payload}) => this.receive(payload)).then(release => {
            if (this.destroy.destroyed) {
                release();
                return false;
            }
            this.release = release;
            return true;
        }).catch(() => {
            this.ready = null;
            return false;
        });
    }

    private receive(event: StreamEvent): void {
        const request = this.active();
        if (!request || !event || event.id !== request.id || event.workspace_generation !== request.native ||
            !this.current(request)) return;
        switch (event.type) {
            case 'started':
                this.update(request.id, answer => ({...answer, status: 'streaming'}));
                break;
            case 'delta':
                if (typeof event.text === 'string') {
                    this.pendingText += event.text.slice(0, MAX_ANSWER - this.pendingText.length);
                    this.frame ??= globalThis.requestAnimationFrame(() => this.flushText(request));
                }
                break;
            case 'sources':
                if (Array.isArray(event.citations)) {
                    const observed = isAgentObservation(event.observed) ? event.observed : undefined;
                    this.update(request.id, answer => ({
                        ...answer, references: event.citations.slice(0, 8).filter(isReference), observed,
                    }));
                }
                break;
            case 'finished':
                if (['completed', 'retrieval_only', 'cancelled', 'error'].includes(event.status)) {
                    this.finish(request, event.status, typeof event.message === 'string' ? event.message : undefined);
                }
                break;
        }
    }

    private current(request: ActiveQuestion): boolean {
        return !this.destroy.destroyed && request.scope === this.editor.workspaceGeneration() &&
            request.native === this.viewport.state()?.workspace_generation;
    }

    private flushText(request: ActiveQuestion): void {
        if (this.frame !== null) globalThis.cancelAnimationFrame(this.frame);
        this.frame = null;
        const text = this.pendingText;
        this.pendingText = '';
        if (!text || this.active() !== request || !this.current(request)) return;
        this.update(request.id, answer => ({...answer, text: answer.text + text.slice(0, MAX_ANSWER - answer.text.length)}));
    }

    private finish(request: ActiveQuestion, status: FinishStatus, message?: string): void {
        this.flushText(request);
        this.active.set(null);
        this.update(request.id, answer => ({...answer, status, message}));
    }

    private update(id: string, change: (answer: AgentAnswer) => AgentAnswer): void {
        this.history.update(history => history.map(answer => answer.id === id ? change(answer) : answer));
    }
}

function agentError(error: unknown): string {
    if (error instanceof Error) return error.message;
    if (typeof error === 'object' && error && 'message' in error && typeof error.message === 'string') {
        return error.message;
    }
    return 'The local Agent could not start.';
}

function isReference(hit: AgentReference): boolean {
    const citation = hit?.citation;
    return !!citation && (citation.corpus === 'engine-help' || citation.corpus === 'active-project') &&
        typeof citation.relative_path === 'string' && citation.relative_path.length <= 512 &&
        typeof citation.heading === 'string' && citation.heading.length <= 512 &&
        typeof hit.excerpt === 'string' && hit.excerpt.length <= 2_048;
}

function isAgentObservation(value: unknown): value is AgentObservation {
    if (typeof value !== 'object' || value === null) return false;
    const observation = value as Partial<AgentObservation>;
    const transform = observation.transform;
    const vector = (candidate: unknown) => Array.isArray(candidate) && candidate.length === 3 &&
        candidate.every(coordinate => typeof coordinate === 'number' && Number.isFinite(coordinate));
    return typeof observation.name === 'string' && observation.name.length <= 512 &&
        typeof observation.entity_key === 'string' && observation.entity_key.length <= 256 &&
        !!transform && vector(transform.position) && vector(transform.rotation) && vector(transform.scale) &&
        Array.isArray(observation.components) && observation.components.length <= 16 &&
        observation.components.every(component => component &&
            typeof component.id === 'string' && component.id.length <= 256 &&
            typeof component.type_id === 'string' && component.type_id.length <= 128 &&
            Number.isSafeInteger(component.schema_version) && typeof component.enabled === 'boolean') &&
        (observation.selected_component === undefined || observation.selected_component === null ||
            observation.components.some(component => component.id === observation.selected_component));
}
