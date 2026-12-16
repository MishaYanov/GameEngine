import {Component, computed, input, linkedSignal, model, signal} from '@angular/core';
import {parseF32} from '../../../../core/editor/authoring-number';
import {
    MAX_SHADER_NODES, MAX_SHADER_SUBGRAPHS, type ShaderGraph, type ShaderNode,
} from '../../../../core/editor/shader-graph.models';
import {EditorGraph, type GraphCanvasEdit, type GraphCanvasSelection} from '../../../../shared/components/graph/graph';
import {connectionError, graphPorts, type GraphPoint} from '../../../../shared/components/graph/graph.models';
import type {ParameterDraft} from './material-draft';
import {shaderDocument} from './shader-graph-canvas';
import {
    addShaderSubgraph, newShaderNode, NODE_LABELS, OUTPUT_NODE, removeShaderNode, removeShaderSubgraph,
    replaceCanvas, shaderCanvas, type ShaderCanvas, type ShaderKind, shaderInputs, wireShader, wireSource,
} from './shader-graph-draft';

interface GraphEdit {
    readonly graph: ShaderGraph;
    readonly scope: string;
    readonly selection: GraphCanvasSelection | null;
}

@Component({
    selector: 'editor-shader-graph-editor',
    imports: [EditorGraph],
    templateUrl: './shader-graph-editor.html',
    styleUrls: ['./material-fields.scss', './shader-graph-editor.scss'],
})
export class ShaderGraphEditor {
    readonly graph = model.required<ShaderGraph>();
    readonly parameters = input.required<readonly ParameterDraft[]>();
    readonly disabled = input(false);
    protected readonly scope = signal('');
    protected readonly selection = signal<GraphCanvasSelection | null>(null);
    protected readonly revision = signal(0);
    protected readonly past = signal<readonly GraphEdit[]>([]);
    protected readonly future = signal<readonly GraphEdit[]>([]);
    protected readonly error = signal('');
    protected readonly labels = NODE_LABELS;
    protected readonly channels = ['Red', 'Green', 'Blue'];
    protected readonly maxNodes = MAX_SHADER_NODES;
    protected readonly maxGroups = MAX_SHADER_SUBGRAPHS;
    protected readonly groups = computed(() => this.graph().subgraphs ?? []);
    protected readonly canvas = computed(() => shaderCanvas(this.graph(), this.scope()));
    protected readonly exposed = computed(() => this.parameters().filter(row => row.type === 'float' || row.type === 'color'));
    protected readonly kinds = computed(() => (Object.keys(NODE_LABELS) as ShaderKind[]).filter(kind =>
        kind !== 'input' && (kind !== 'call' || (!this.scope() && this.groups().length))));
    private readonly outputPosition = linkedSignal({source: this.scope, computation: (): GraphPoint | null => null});
    protected readonly document = computed(() =>
        shaderDocument(this.graph(), this.canvas(), this.parameters(), this.outputPosition()));
    protected readonly selected = computed(() => {
        const selection = this.selection();
        return selection?.kind === 'node' ? this.canvas().nodes.find(node => node.id === selection.id) : undefined;
    });
    protected readonly selectedWire = computed(() => {
        const selection = this.selection();
        return selection?.kind === 'connection' ? this.document().connections.find(edge => edge.id === selection.id) : undefined;
    });
    protected readonly plugs = computed(() => {
        const selected = this.selected();
        const targets = selected && shaderInputs(selected).length ? [selected.id, OUTPUT_NODE] : [OUTPUT_NODE];
        const document = this.document();
        return targets.flatMap(id => {
            const target = document.nodes.find(item => item.id === id)!;
            return graphPorts(target, 'input').map(port => {
                const value = wireSource(this.canvas(), id, port.id);
                const options = this.canvas().nodes.filter(node => node.id === value ||
                    !connectionError(document, {node: node.id, port: 'result'}, {node: id, port: port.id}));
                const label = id === OUTPUT_NODE
                    ? (this.scope() ? 'Subgraph output' : port.id === 'base_color' ? 'Base color output' : 'Emission output')
                    : id + ' · ' + port.label;
                return {id, port: port.id, label, value, options};
            });
        });
    });

    protected choose(scope: string): void {
        if (this.disabled() || (scope && !this.groups().some(group => group.id === scope))) return;
        this.show(scope, null);
    }

    protected addGroup(): void {
        const graph = addShaderSubgraph(this.graph());
        if (graph !== this.graph()) this.commit(graph, graph.subgraphs!.at(-1)!.id, null);
    }

    protected removeGroup(): void {
        if (this.scope()) this.commit(removeShaderSubgraph(this.graph(), this.scope()), '', null);
    }

    protected add(kind: string): void {
        const op = this.kinds().find(value => value === kind);
        if (!op || this.canvas().nodes.length >= MAX_SHADER_NODES) return;
        const name = op === 'call' ? this.groups()[0]?.id : this.exposed()[0]?.name;
        const node = newShaderNode(this.canvas(), op, name);
        this.changeCanvas({...this.canvas(), nodes: [...this.canvas().nodes, node]}, {kind: 'node', id: node.id});
    }

    protected edit(event: GraphCanvasEdit): void {
        if (this.disabled()) return;
        switch (event.kind) {
            case 'connect':
                if (event.revision === this.revision()) this.connect(event.to.node, event.to.port, event.from.node);
                break;
            case 'remove_connection': {
                const edge = this.document().connections.find(edge => edge.id === event.id);
                if (edge) this.connect(edge.to.node, edge.to.port, '');
                break;
            }
            case 'remove_node': {
                const next = removeShaderNode(this.canvas(), event.id);
                if (next !== this.canvas()) this.changeCanvas(next, null);
                break;
            }
            case 'move_node': {
                if (event.id === OUTPUT_NODE) this.outputPosition.set(event.position);
                else {
                    const node = this.canvas().nodes.find(item => item.id === event.id);
                    if (node) this.replace({...node, position: event.position});
                }
                break;
            }
        }
    }

    protected connect(target: string, port: string, source: string): void {
        if (source === wireSource(this.canvas(), target, port)) return;
        if (source) {
            const error = connectionError(this.document(), {node: source, port: 'result'}, {node: target, port});
            if (error) {
                this.error.set(error);
                return;
            }
        }
        this.changeCanvas(wireShader(this.canvas(), target, port, source),
            target === OUTPUT_NODE ? null : {kind: 'node', id: target});
    }

    protected literal(node: ShaderNode, value: string, channel = 0): void {
        const number = parseF32(value) ?? NaN;
        if (node.op === 'float') this.replace({...node, value: number});
        if (node.op === 'color') {
            const rgb: [number, number, number] = [...node.value];
            rgb[channel] = number;
            this.replace({...node, value: rgb});
        }
    }

    protected reference(node: ShaderNode, name: string): void {
        if (node.op === 'parameter' || node.op === 'call') this.replace({...node, name});
    }

    protected display(value: number): string {
        return Number.isFinite(value) ? String(value) : '';
    }

    protected travel(reverse: boolean): void {
        const source = reverse ? this.past : this.future;
        const destination = reverse ? this.future : this.past;
        const entry = source().at(-1);
        if (!entry || this.disabled()) return;
        source.update(list => list.slice(0, -1));
        destination.update(list => [...list, this.current()]);
        this.graph.set(entry.graph);
        this.show(entry.scope, entry.selection);
    }

    private replace(node: ShaderNode): void {
        this.changeCanvas({...this.canvas(), nodes: this.canvas().nodes.map(item => item.id === node.id ? node : item)});
    }

    private changeCanvas(canvas: ShaderCanvas, selection = this.selection()): void {
        this.commit(replaceCanvas(this.graph(), this.scope(), canvas), this.scope(), selection);
    }

    private current(): GraphEdit {
        return {graph: this.graph(), scope: this.scope(), selection: this.selection()};
    }

    private commit(graph: ShaderGraph, scope: string, selection: GraphCanvasSelection | null): void {
        if (this.disabled()) return;
        this.past.update(list => [...list.slice(-47), this.current()]);
        this.future.set([]);
        this.graph.set(graph);
        this.show(scope, selection);
    }

    private show(scope: string, selection: GraphCanvasSelection | null): void {
        this.revision.update(value => value + 1);
        this.error.set('');
        this.scope.set(scope);
        this.selection.set(selection);
    }
}
