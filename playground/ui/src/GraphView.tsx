// Draws the canvas with XY Flow, laid out left to right by dagre. The whole canvas is laid out again after every
// change; nodes slide to their new places and the view fits them.
//
// Layout, in order:
// 1. dagre places nodes in columns, one per step from the start.
// 2. A column taller than MAX_COLUMN_HEIGHT (a hub's 130 followers, or 150 starts with no links) is folded into
//    a block of side-by-side columns, and the columns right of it move over to make room.
// 3. Above LABEL_LIMIT links, link labels are hidden; the arrows stay.

import dagre from "@dagrejs/dagre";
import {
  Background,
  Controls,
  Handle,
  MarkerType,
  Position,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
  type Edge,
  type Node,
  type NodeProps,
} from "@xyflow/react";
import { useEffect, useMemo, type MouseEvent } from "react";
import { linkId, type Canvas, type CanvasNode } from "./canvas";
import { colourOf, type TypeColours } from "./nodeTypes";

const NODE_WIDTH = 140;
const NODE_HEIGHT = 48;
const COLUMN_STEP = NODE_WIDTH + 40;
const ROW_STEP = NODE_HEIGHT + 22;
const MAX_COLUMN_HEIGHT = 12;
const LABEL_LIMIT = 40;
// Low enough to fit a few hundred nodes; XY Flow's default of 0.5 can't.
const MIN_ZOOM = 0.05;
// XY Flow 13 reads a bare number as pixels, so the padding is a percentage string.
const FIT_OPTIONS = { padding: "12%", minZoom: MIN_ZOOM, maxZoom: 1.5 } as const;
const FIT_DURATION_MS = 500;

type EntityNode = Node<{ node: CanvasNode; colour: string; selected: boolean; added: boolean }, "entity">;

function Entity({ data }: NodeProps<EntityNode>) {
  const { node, colour, selected, added } = data;
  const classes = ["entity", `role-${node.role}`, selected ? "is-selected" : "", added ? "is-new" : ""].join(" ");

  return (
    <div className={classes} style={{ borderColor: colour, width: NODE_WIDTH, height: NODE_HEIGHT }}>
      <Handle type="target" position={Position.Left} />
      <div className="entity-key">{node.key}</div>
      <div className="entity-type">
        <span className="swatch" style={{ background: colour }} />
        {node.type} · {node.role}
      </div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
}

const nodeTypes = { entity: Entity };

type Point = { x: number; y: number };

/** Step 1: dagre's centre point for every node. */
function dagrePositions(canvas: Canvas): Map<string, Point> {
  const graph = new dagre.graphlib.Graph();
  graph.setGraph({ rankdir: "LR", nodesep: 22, ranksep: 90 });
  graph.setDefaultEdgeLabel(() => ({}));

  for (const node of canvas.nodes) {
    graph.setNode(node.id, { width: NODE_WIDTH, height: NODE_HEIGHT });
  }

  for (const link of canvas.links) {
    graph.setEdge(link.from, link.to);
  }

  dagre.layout(graph);

  return new Map(canvas.nodes.map((node) => [node.id, { x: graph.node(node.id).x, y: graph.node(node.id).y }]));
}

/** Step 2: folds each too-tall column into side-by-side columns, moving later columns right. */
function foldTallColumns(positions: Map<string, Point>): Map<string, Point> {
  const columns = new Map<number, string[]>();

  for (const [id, point] of positions) {
    const x = Math.round(point.x);
    columns.set(x, [...(columns.get(x) ?? []), id]);
  }

  const folded = new Map<string, Point>();
  let shift = 0;

  for (const x of [...columns.keys()].sort((left, right) => left - right)) {
    const ids = columns.get(x)!.sort((left, right) => positions.get(left)!.y - positions.get(right)!.y);

    if (ids.length <= MAX_COLUMN_HEIGHT) {
      for (const id of ids) folded.set(id, { x: x + shift, y: positions.get(id)!.y });
      continue;
    }

    const rows = Math.max(MAX_COLUMN_HEIGHT, Math.ceil(Math.sqrt(ids.length)));
    const centreY = ids.reduce((sum, id) => sum + positions.get(id)!.y, 0) / ids.length;
    const top = centreY - ((rows - 1) * ROW_STEP) / 2;

    ids.forEach((id, index) => {
      const column = Math.floor(index / rows);
      folded.set(id, { x: x + shift + column * COLUMN_STEP, y: top + (index % rows) * ROW_STEP });
    });

    shift += (Math.ceil(ids.length / rows) - 1) * COLUMN_STEP;
  }

  return folded;
}

function layout(canvas: Canvas, colours: TypeColours, selectedId: string | null, newIds: Set<string>) {
  const positions = foldTallColumns(dagrePositions(canvas));

  const nodes: EntityNode[] = canvas.nodes.map((node) => {
    const centre = positions.get(node.id)!;

    return {
      id: node.id,
      type: "entity",
      position: { x: centre.x - NODE_WIDTH / 2, y: centre.y - NODE_HEIGHT / 2 },
      width: NODE_WIDTH,
      height: NODE_HEIGHT,
      data: {
        node,
        colour: colourOf(colours, node.type),
        selected: node.id === selectedId,
        added: newIds.has(node.id),
      },
    };
  });

  const labelled = canvas.links.length <= LABEL_LIMIT;

  const edges: Edge[] = canvas.links.map((link) => ({
    id: linkId(link),
    source: link.from,
    target: link.to,
    label: labelled ? link.type : undefined,
    markerEnd: { type: MarkerType.ArrowClosed, width: 18, height: 18 },
    className: "link",
  }));

  return { nodes, edges, labelled };
}

/** A strip above the graph: node types with their colour and how many are on the canvas, and what borders mean. */
function Legend({ canvas, colours, labelled }: { canvas: Canvas; colours: TypeColours; labelled: boolean }) {
  const counts = new Map<string, number>();

  for (const node of canvas.nodes) {
    counts.set(node.type, (counts.get(node.type) ?? 0) + 1);
  }

  return (
    <div className="legend">
      {[...colours].map(([type, colour]) => (
        <span key={type} className={counts.has(type) ? "legend-item" : "legend-item is-absent"}>
          <span className="swatch" style={{ background: colour }} />
          {type}
          <span className="legend-count">{counts.get(type) ?? 0}</span>
        </span>
      ))}
      <span className="legend-note">thick border: start · dashed: on the way</span>
      {!labelled && <span className="legend-note">link labels hidden above {LABEL_LIMIT} links</span>}
    </div>
  );
}

interface Props {
  canvas: Canvas;
  colours: TypeColours;
  /** Changes when a query replaces the canvas: the view starts over and fits the answer. */
  replaceId: number;
  /** Changes when Search Around adds to the canvas: the view glides to fit everything. */
  mergeId: number;
  selectedId: string | null;
  newIds: Set<string>;
  onSelect: (nodeId: string) => void;
  onNodeMenu: (node: CanvasNode, event: MouseEvent) => void;
  onPaneMenu: (event: MouseEvent | globalThis.MouseEvent) => void;
}

function Flow(props: Omit<Props, "replaceId">) {
  const { canvas, colours, mergeId, selectedId, newIds, onSelect, onNodeMenu, onPaneMenu } = props;
  const { fitView } = useReactFlow();

  const { nodes, edges, labelled } = useMemo(
    () => layout(canvas, colours, selectedId, newIds),
    [canvas, colours, selectedId, newIds],
  );

  useEffect(() => {
    if (mergeId === 0) return;
    requestAnimationFrame(() => fitView({ ...FIT_OPTIONS, duration: FIT_DURATION_MS }));
  }, [mergeId, fitView]);

  return (
    <div className="graph-frame">
      <Legend canvas={canvas} colours={colours} labelled={labelled} />
      <div className="graph-canvas">
        <ReactFlow
          nodes={nodes}
          edges={edges}
          nodeTypes={nodeTypes}
          onNodeClick={(_, node) => onSelect(node.id)}
          onNodeContextMenu={(event, node) => {
            event.preventDefault();
            onNodeMenu(node.data.node, event);
          }}
          onPaneContextMenu={(event) => {
            event.preventDefault();
            onPaneMenu(event);
          }}
          nodesConnectable={false}
          nodesDraggable={false}
          className="dark"
          minZoom={MIN_ZOOM}
          fitView
          fitViewOptions={FIT_OPTIONS}
        >
          <Background />
          <Controls showInteractive={false} />
        </ReactFlow>
      </div>
    </div>
  );
}

export function GraphView({ replaceId, ...props }: Props) {
  return (
    <ReactFlowProvider key={replaceId}>
      <Flow {...props} />
    </ReactFlowProvider>
  );
}
