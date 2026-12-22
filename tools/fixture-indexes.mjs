// Serves recorded scholarly-index responses, so the app can be run and tested without internet access.
// Usage: node tools/fixture-indexes.mjs [port]; then point OPENALEX_URL, CROSSREF_URL and ARXIV_URL at it.
import { createServer } from "node:http";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const fixtures = fileURLToPath(new URL("../crates/research/tests/fixtures/", import.meta.url));
const routes = {
  "/openalex/works": ["openalex_works.json", "application/json"],
  "/crossref/works": ["crossref_works.json", "application/json"],
  "/arxiv/api/query": ["arxiv_search.xml", "application/atom+xml"],
};
const port = Number(process.argv[2] ?? 8799);

createServer((request, response) => {
  const route = routes[new URL(request.url, "http://localhost").pathname];
  if (!route) {
    response.writeHead(404).end();
    return;
  }
  response.writeHead(200, { "content-type": route[1] }).end(readFileSync(fixtures + route[0]));
}).listen(port, "127.0.0.1", () => console.log(`fixture indexes on http://127.0.0.1:${port}`));
