// Turns a ProximaDB answer into what GQL's RETURN gives as rows.

import type { ResultLink, ResultNode } from "./api";

/** Nodes and links with an optional path length: a ProximaDB answer, or what is on the canvas. */
export interface DrawnGraph<N extends ResultNode> {
  nodes: N[];
  links: ResultLink[];
  path_length?: number;
}

/**
 * The nodes a RETURN gives as rows: the matches; for a path, every node on it from the start; and when nothing
 * but starts came back, the starts.
 */
export function resultRows<N extends ResultNode>(result: DrawnGraph<N>): N[] {
  if (result.path_length !== undefined) {
    return pathOrder(result);
  }

  const matches = result.nodes.filter((node) => node.role === "match");

  if (matches.length > 0) {
    return matches;
  }

  return result.nodes.filter((node) => node.role === "start");
}

/** Walks the path's links from the start. Links are written side a to side b, so they're followed either way. */
function pathOrder<N extends ResultNode>(result: DrawnGraph<N>): N[] {
  const byId = new Map(result.nodes.map((node) => [node.id, node]));
  const neighbours = new Map<string, string[]>();

  for (const link of result.links) {
    neighbours.set(link.from, [...(neighbours.get(link.from) ?? []), link.to]);
    neighbours.set(link.to, [...(neighbours.get(link.to) ?? []), link.from]);
  }

  const start = result.nodes.find((node) => node.role === "start");

  if (!start) {
    return result.nodes;
  }

  const ordered: N[] = [];
  const seen = new Set<string>();
  let current: string | undefined = start.id;

  while (current !== undefined && !seen.has(current)) {
    seen.add(current);
    ordered.push(byId.get(current)!);
    current = neighbours.get(current)?.find((next) => !seen.has(next));
  }

  return ordered;
}
