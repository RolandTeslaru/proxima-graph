// Example queries in GQL, on the playground graph (playground/data).

export interface Example {
  title: string;
  query: string;
  params?: Record<string, unknown>;
}

export const EXAMPLES: Example[] = [
  { title: "One node by key", query: "MATCH (a:User {nodeId: 'ana'}) RETURN a" },
  { title: "Every active user", query: "MATCH (a:User WHERE a.status = 'active') RETURN a" },
  { title: "Who ana follows", query: "MATCH (a:User {nodeId: 'ana'})-[:FOLLOWS]->(b) RETURN b" },
  { title: "Who follows ana", query: "MATCH (a:User {nodeId: 'ana'})<-[:FOLLOWS]-(b) RETURN b" },
  { title: "Any outgoing link", query: "MATCH (a:User {nodeId: 'ana'})-[]->(b) RETURN b" },
  { title: "One or two steps", query: "MATCH (a:User {nodeId: 'ana'})-[:FOLLOWS]->{1,2}(b) RETURN b" },
  {
    title: "Count, not the start",
    query: "MATCH (a:User {nodeId: 'ana'})-[:FOLLOWS]->{1,3}(b) WHERE b <> a RETURN count(b)",
  },
  {
    title: "With a parameter",
    query: "MATCH (a:User {nodeId: $id})-[:FOLLOWS]->(b) RETURN b",
    params: { id: "ana" },
  },
  {
    title: "Shortest path",
    query: "MATCH p = ANY SHORTEST (a:User {nodeId: 'dan'})-[]->{1,6}(b:Device {nodeId: 'd1'}) RETURN p",
  },
  {
    title: "Who works at a company",
    query: "MATCH (a:Company {nodeId: 'co01'})<-[:WORKS_AT]-(b:User) RETURN b",
  },
  {
    title: "Products bought, through Purchase",
    query: "MATCH (a:User {nodeId: 'ana'})-[:`BOUGHT.a`|`BOUGHT.b`]->{2}(b:Product) RETURN b",
  },
  { title: "Posts a user wrote", query: "MATCH (a:User {nodeId: 'ana'})-[:WROTE]->(b:Post) RETURN b" },
  {
    title: "Count premium followers of a hub",
    query: "MATCH (a:User {nodeId: 'star'})<-[:FOLLOWS]-(b:User WHERE b.premium = true) RETURN count(b)",
  },
  {
    title: "Active followers within 3 steps",
    query: "MATCH (a:User {nodeId: 'ana'})((x)-[:FOLLOWS]->(y) WHERE y.status = 'active'){1,3}(b:User) RETURN b",
  },
  { title: "A hub's followers (131)", query: "MATCH (a:User {nodeId: 'star'})<-[:FOLLOWS]-(b:User) RETURN b" },
];
