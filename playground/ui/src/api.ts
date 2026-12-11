// Typed calls to proxima-server (proxied by Vite): POST /gql, GET /schema, GET /node.

export type Role = "start" | "match" | "via";

export interface ResultNode {
  id: string;
  type: string;
  key: string;
  role: Role;
}

export interface ResultLink {
  type: string;
  from: string;
  to: string;
}

export interface QueryResult {
  nodes: ResultNode[];
  links: ResultLink[];
  count: number;
  truncated: boolean;
  path_length?: number;
  seq: number;
  /** Engine time, from the response's statistics. */
  engineMicros: number | null;
}

export type Properties = Record<string, string | null>;

/** A failed call, with the message the server sent. */
export class ApiError extends Error {}

async function errorMessage(response: Response): Promise<string> {
  const text = await response.text();

  try {
    const body = JSON.parse(text) as { error?: string; at?: number; end?: number; code?: string };
    if (body.error) {
      const rule = body.code ? `${body.code}: ` : "";
      const where =
        body.at === undefined ? "" : body.end === undefined ? ` (at byte ${body.at})` : ` (bytes ${body.at}..${body.end})`;
      return `${rule}${body.error}${where}`;
    }
  } catch {
    // Not JSON, e.g. the proxy's own error when ProximaDB isn't running.
  }

  return `${response.status} ${response.statusText}${text ? `: ${text}` : ""}`;
}

/** One token from proxima-gql's lexer: the token itself, the text it came from and its byte range. */
export interface ParsedToken {
  token: string;
  text: string;
  start: number;
  end: number;
}

/**
 * What proxima-gql made of a query: its tokens, its syntax tree, and the query checked against the graph (variables
 * with their node types, hops with their link types, typed filters and columns), each as JSON.
 */
export interface ParsedQuery {
  tokens: ParsedToken[];
  tree: object;
  checked: object;
  /** Valid, but probably not meant: patterns nothing links, comparisons with NULL, LIMIT without ORDER BY, … */
  warnings: QueryWarning[];
}

export interface QueryWarning {
  code: string;
  message: string;
  /** Where in the query, in bytes, when the warning is about one place. */
  at: number | null;
  end: number | null;
}

/**
 * What `POST /gql` answers. Once queries run: the rows `RETURN` asked for, the graph to draw (every node and link in
 * the rows, each once), and statistics. For now the server only parses, so a valid query comes back as `parsed`.
 */
type GqlResponse =
  | { parsed: ParsedQuery }
  | {
      columns: string[];
      rows: unknown[][];
      graph: { nodes: ResultNode[]; links: ResultLink[] };
      stats: { rows: number; engine_us: number; truncated: boolean; path_length?: number };
    };

export type GqlAnswer = { kind: "result"; result: QueryResult } | { kind: "parsed"; parsed: ParsedQuery };

export async function runGql(query: string, params: Record<string, unknown>): Promise<GqlAnswer> {
  const response = await fetch("/gql", {
    method: "POST",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ query, params }),
  });

  if (!response.ok) {
    throw new ApiError(await errorMessage(response));
  }

  const body = (await response.json()) as GqlResponse;

  if ("parsed" in body) {
    return { kind: "parsed", parsed: body.parsed };
  }

  return {
    kind: "result",
    result: {
      nodes: body.graph.nodes,
      links: body.graph.links,
      count: body.stats.rows,
      truncated: body.stats.truncated,
      path_length: body.stats.path_length,
      seq: 0,
      engineMicros: body.stats.engine_us,
    },
  };
}

/** A query whose answer is drawn (Search Around): only a result will do. */
export async function runQuery(query: string, params: Record<string, unknown>): Promise<QueryResult> {
  const answer = await runGql(query, params);

  if (answer.kind === "parsed") {
    throw new ApiError("the query is valid GQL, but running queries isn't built yet");
  }

  return answer.result;
}

/** A property's kind: string, integer, long, double, boolean, date or timestamp. */
export type PropertyKind = string;

export interface Schema {
  nodeTypes: { name: string; primaryKey: string; properties: Record<string, PropertyKind> }[];
  /** Link types a query can name; an object-backed one appears as its `.a` and `.b` halves. */
  linkTypes: { name: string; fromType: string; toType: string }[];
  /** Object-backed link types, e.g. BOUGHT from User to Product through Purchase. */
  throughLinks: { name: string; fromType: string; toType: string; through: string }[];
}

export async function fetchSchema(): Promise<Schema> {
  const response = await fetch("/schema");

  if (!response.ok) {
    throw new ApiError(await errorMessage(response));
  }

  return (await response.json()) as Schema;
}

export async function fetchProperties(type: string, key: string): Promise<Properties> {
  const query = new URLSearchParams({ type, key });
  const response = await fetch(`/node?${query}`);

  if (!response.ok) {
    throw new ApiError(await errorMessage(response));
  }

  const body = (await response.json()) as { properties: Properties };
  return body.properties;
}
