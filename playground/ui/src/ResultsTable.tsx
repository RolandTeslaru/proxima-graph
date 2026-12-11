// The canvas as rows, in Blueprint's data table. Selection is controlled: the selected node's row is highlighted,
// and clicking any cell selects that row's node. Right-clicking a row opens the same menu as the graph.

import { Cell, Column, Regions, SelectionModes, Table, type MenuContext, type Region } from "@blueprintjs/table";
import { useEffect, useRef, useState, type JSX } from "react";
import type { PropertyKind, Properties, Schema } from "./api";
import type { CanvasNode } from "./canvas";
import { isNumeric, propertyKind } from "./nodeTypes";
import { PropertyValue } from "./PropertyValue";

const CHAR_WIDTH = 8;
const CELL_PADDING = 28;
const MIN_COLUMN_WIDTH = 80;
// Left free when stretching, so rounding never adds a horizontal scrollbar.
const FILL_SLACK = 4;

interface TableColumn {
  name: string;
  text: (row: CanvasNode) => string | null | undefined;
  /** For property columns: the property's kind on this row's node type. */
  kind?: (row: CanvasNode) => PropertyKind | undefined;
  mono: boolean;
}

/** Width that fits the column's name and its longest value. */
function naturalWidth(column: TableColumn, rows: CanvasNode[]): number {
  const lengths = rows.map((row) => (column.text(row) ?? "null").length);
  const longest = Math.max(column.name.length, ...lengths);

  return Math.max(MIN_COLUMN_WIDTH, longest * CHAR_WIDTH + CELL_PADDING);
}

/** Natural widths, stretched to fill the panel until the user resizes a column. */
function columnWidths(columns: TableColumn[], natural: number[], panelWidth: number, resized: Map<string, number>) {
  if (resized.size > 0) {
    return columns.map((column, index) => resized.get(column.name) ?? natural[index]);
  }

  const total = natural.reduce((sum, width) => sum + width, 0);
  const available = panelWidth - FILL_SLACK;

  if (available <= total) {
    return natural;
  }

  const scale = available / total;
  return natural.map((width) => Math.floor(width * scale));
}

/** Tracks an element's width. */
function useWidth() {
  const ref = useRef<HTMLDivElement>(null);
  const [width, setWidth] = useState(0);

  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => setWidth(entry.contentRect.width));
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);

  return [ref, width] as const;
}

interface Props {
  rows: CanvasNode[];
  /** Set for a count-only query: the table shows the count instead of rows. */
  count: number | null;
  /** Adds the "added by" column, once Search Around has run. */
  expanded: boolean;
  /** Changes when a query replaces the canvas; column resizes start over. */
  replaceId: number;
  properties: Map<string, Properties>;
  schema: Schema | null;
  selectedId: string | null;
  onSelect: (nodeId: string) => void;
  rowMenu: (row: CanvasNode) => JSX.Element;
}

export function ResultsTable({ rows, count, replaceId, ...props }: Props) {
  const [ref, panelWidth] = useWidth();
  const [resized, setResized] = useState(new Map<string, number>());

  useEffect(() => setResized(new Map()), [replaceId]);

  return (
    <div ref={ref} className="table-fill">
      {count !== null ? (
        <CountTable count={count} width={panelWidth} />
      ) : (
        rows.length > 0 && (
          <RowsTable rows={rows} panelWidth={panelWidth} resized={resized} onResize={setResized} {...props} />
        )
      )}
    </div>
  );
}

/** A count-only query: one row, one column. */
function CountTable({ count, width }: { count: number; width: number }) {
  const countColumn: TableColumn = { name: "count", text: () => String(count), mono: true };

  return (
    <Table
      numRows={1}
      enableRowHeader={false}
      selectionModes={SelectionModes.NONE}
      columnWidths={columnWidths([countColumn], [MIN_COLUMN_WIDTH], width, new Map())}
    >
      <Column name="count" cellRenderer={() => <Cell className="mono">{count}</Cell>} />
    </Table>
  );
}

interface RowsTableProps extends Omit<Props, "count" | "replaceId"> {
  panelWidth: number;
  resized: Map<string, number>;
  onResize: (resized: Map<string, number>) => void;
}

function RowsTable(props: RowsTableProps) {
  const { rows, expanded, properties, schema, selectedId, onSelect, rowMenu, panelWidth, resized, onResize } = props;
  const propertyNames = [...new Set(rows.flatMap((row) => Object.keys(properties.get(row.id) ?? {})))];

  const columns: TableColumn[] = [
    { name: "type", text: (row) => row.type, mono: false },
    { name: "key", text: (row) => row.key, mono: true },
    { name: "role", text: (row) => row.role, mono: false },
    ...(expanded ? [{ name: "added by", text: (row: CanvasNode) => row.addedBy ?? "query", mono: false }] : []),
    ...propertyNames.map((name) => ({
      name,
      text: (row: CanvasNode) => properties.get(row.id)?.[name],
      kind: (row: CanvasNode) => propertyKind(schema, row.type, name),
      mono: true,
    })),
  ];

  const natural = columns.map((column) => naturalWidth(column, rows));
  const widths = columnWidths(columns, natural, panelWidth, resized);

  const selectedRow = rows.findIndex((row) => row.id === selectedId);
  const selectedRegions = selectedRow === -1 ? [] : [Regions.row(selectedRow)];

  function select(regions: Region[]) {
    const rowRange = regions.at(-1)?.rows;
    if (!rowRange) return;
    onSelect(rows[rowRange[0]].id);
  }

  function resize(index: number, width: number) {
    onResize(new Map(resized).set(columns[index].name, width));
  }

  function menu(context: MenuContext) {
    const row = rows[context.getTarget().rows![0]];
    return rowMenu(row);
  }

  return (
    <Table
      numRows={rows.length}
      enableRowHeader={false}
      enableMultipleSelection={false}
      selectionModes={SelectionModes.ROWS_AND_CELLS}
      selectedRegionTransform={(region) => Regions.row(region.rows![0])}
      selectedRegions={selectedRegions}
      onSelection={select}
      columnWidths={widths}
      onColumnWidthChanged={resize}
      bodyContextMenuRenderer={menu}
      cellRendererDependencies={[rows, properties, expanded, schema]}
    >
      {columns.map((column) => (
        <Column
          key={column.name}
          name={column.name}
          cellRenderer={(rowIndex) => {
            const row = rows[rowIndex];
            const kind = column.kind?.(row);
            const classes = [column.mono ? "mono" : "", isNumeric(kind) ? "numeric" : ""].join(" ");

            return (
              <Cell className={classes}>
                <PropertyValue value={column.text(row)} kind={kind} />
              </Cell>
            );
          }}
        />
      ))}
    </Table>
  );
}
