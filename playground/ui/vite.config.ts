import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// proxima-server's routes; start it on this address first (see playground/README.md).
//
// Vite matches a proxy key as a path prefix, so a plain "/node" would also catch "/node_modules/…" and send
// Vite's own files to proxima-server. A key starting with "^" is a regular expression: this one is /node exactly,
// with or without a query string.
const proximaServer = "http://127.0.0.1:7600";
const routes = {
  "/gql": proximaServer,
  "/schema": proximaServer,
  "/health": proximaServer,
  "^/node(\\?.*)?$": proximaServer,
};

export default defineConfig({
  plugins: [react()],
  server: { proxy: routes },
  preview: { proxy: routes },
});
