// The GQL behind each Search Around, newest first, so every click can be read as a query.

import { Card, H6 } from "@blueprintjs/core";
import { SEARCH_AROUND_LIMIT } from "./searchAround";

export interface SearchAroundRun {
  /** E.g. "FOLLOWS ← User from ana". */
  label: string;
  query: string;
  params: Record<string, unknown>;
  /** Every neighbour, as counted by ProximaDB; only the first SEARCH_AROUND_LIMIT are drawn. */
  count: number;
  /** New matches put on the canvas. */
  added: number;
  /** New nodes on the way to them, e.g. the Purchases of a two-step BOUGHT. */
  addedOnTheWay: number;
  engineMicros: number | null;
}

/** E.g. "3 found, 2 added", "added 50 of 1,234", "4 found, 4 added, plus 4 on the way". */
export function runSummary(run: SearchAroundRun): string {
  const onTheWay = run.addedOnTheWay > 0 ? `, plus ${run.addedOnTheWay} on the way` : "";

  if (run.count > SEARCH_AROUND_LIMIT) {
    return `added ${run.added} of ${run.count.toLocaleString()} (the first ${SEARCH_AROUND_LIMIT} only)${onTheWay}`;
  }

  return `${run.count} found, ${run.added} added${onTheWay}`;
}

export function RunQuery({ run }: { run: SearchAroundRun }) {
  return (
    <code className="run-query">
      {run.query}
      <span className="run-params"> params {JSON.stringify(run.params)}</span>
    </code>
  );
}

export function SearchHistory({ runs }: { runs: SearchAroundRun[] }) {
  if (runs.length === 0) return null;

  return (
    <Card className="history" compact>
      <H6>Search Around history</H6>
      <ol className="history-list">
        {runs.map((run, index) => (
          <li key={runs.length - index}>
            <div>
              <strong>{run.label}</strong>: {runSummary(run)}
            </div>
            <RunQuery run={run} />
          </li>
        ))}
      </ol>
    </Card>
  );
}
