# Playground

A web app for trying GQL against proxima-server: a query editor, the answer as a graph and as a table, a node's
properties, and Search Around from a right-click.

| Folder | What |
|---|---|
| `data/` | `generate.py`, which writes a small sample graph (1,411 nodes, 7 node types, 11 link types) as Parquet, plus its `schema.json` |
| `ui/` | the app: Vite, React, Blueprint.js, XY Flow |

## Run it

1. The sample data, once (needs DuckDB: `pip install duckdb`):

       python3 playground/data/generate.py

2. The server, from the repository root:

       cargo run --release -p proxima-server -- --schema playground/data/schema.json --data playground/data

   It listens on `127.0.0.1:7600`. Add `--snapshot target/playground.proxima` to write a snapshot on the first run and
   start from it afterwards.

3. The app:

       cd playground/ui && npm install && npm run dev

   Open the address it prints. Vite sends `/gql`, `/schema`, `/node` and `/health` on to the server.

## Status

The server parses GQL but doesn't run queries yet: a query with a mistake comes back with where the mistake is, and a
correct one with "running queries isn't built yet". The schema, node properties and the Search Around menu work.
