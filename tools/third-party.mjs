// Lists every third-party component that ships in the server binary and the web bundle.
// Writes legal/licenses.md (the summary page) and web/public/third-party-licenses.txt (full license texts).
// Usage: node tools/third-party.mjs   (run after `npm ci` in web/, and whenever dependencies change)
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const LICENSE_FILE = /^(licen[sc]e|copying|notice|unlicense)/i;
// Licenses that allow use in a closed or open product with attribution only.
const PERMISSIVE = new Set([
  "MIT", "MIT-0", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unicode-3.0", "Unicode-DFS-2016",
  "CC0-1.0", "Unlicense", "0BSD", "BSL-1.0", "OFL-1.1", "CDLA-Permissive-2.0",
]);

/// Splits an SPDX expression on an operator that is not inside parentheses.
function splitTopLevel(expression, operator) {
  const parts = [];
  let depth = 0;
  let start = 0;
  for (let i = 0; i < expression.length; i++) {
    if (expression[i] === "(") depth++;
    if (expression[i] === ")") depth--;
    if (depth === 0 && expression.startsWith(operator, i)) {
      parts.push(expression.slice(start, i));
      start = i + operator.length;
    }
  }
  return [...parts, expression.slice(start)].map((part) => part.trim());
}

/// Whether an SPDX expression can be satisfied with permissive licenses alone.
function isPermissive(expression) {
  const either = splitTopLevel(expression, " OR ");
  if (either.length > 1) return either.some(isPermissive);
  const all = splitTopLevel(expression, " AND ");
  if (all.length > 1) return all.every(isPermissive);
  if (expression.startsWith("(") && expression.endsWith(")")) return isPermissive(expression.slice(1, -1));
  return PERMISSIVE.has(expression.split(" WITH ")[0].trim());
}

function licenseTexts(dir) {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .filter((entry) => entry.isFile() && LICENSE_FILE.test(entry.name))
    .map((entry) => entry.name)
    .sort()
    .map((name) => readFileSync(join(dir, name), "utf8").replace(/\r\n/g, "\n").trim());
}

function rustComponents() {
  const args = ["metadata", "--format-version", "1", "--locked"];
  const meta = JSON.parse(execFileSync("cargo", args, { cwd: root, maxBuffer: 1 << 28 }));
  const packages = new Map(meta.packages.map((p) => [p.id, p]));
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const server = meta.packages.find((p) => p.name === "server" && meta.workspace_members.includes(p.id));
  const shipped = new Set();
  const queue = [server.id];
  while (queue.length) {
    const id = queue.pop();
    if (shipped.has(id)) continue;
    shipped.add(id);
    for (const dep of nodes.get(id).deps) {
      // Development-only dependencies are not part of the binary.
      if (dep.dep_kinds.some((k) => k.kind !== "dev")) queue.push(dep.pkg);
    }
  }
  return [...shipped]
    .filter((id) => !meta.workspace_members.includes(id))
    .map((id) => packages.get(id))
    .map((p) => ({
      name: p.name,
      version: p.version,
      license: (p.license ?? "see license file").replaceAll("/", " OR "),
      url: p.repository ?? `https://crates.io/crates/${p.name}`,
      texts: licenseTexts(dirname(p.manifest_path)),
    }));
}

/// A package.json repository value as a web address, when it can be read as one.
function repositoryUrl(repository) {
  if (!repository) return undefined;
  const url = repository.replace(/^git\+/, "").replace(/^git:\/\//, "https://").replace(/^github:/, "").replace(/\.git$/, "");
  if (url.startsWith("https://")) return url;
  return /^[\w.-]+\/[\w.-]+$/.test(url) ? `https://github.com/${url}` : undefined;
}

function webComponents() {
  const web = join(root, "web");
  const lock = JSON.parse(readFileSync(join(web, "package-lock.json"), "utf8"));
  return Object.entries(lock.packages)
    .filter(([path, entry]) => path.startsWith("node_modules/") && !entry.dev)
    .map(([path, entry]) => {
      const manifest = JSON.parse(readFileSync(join(web, path, "package.json"), "utf8"));
      const repository = typeof manifest.repository === "string" ? manifest.repository : manifest.repository?.url;
      const name = path.slice(path.lastIndexOf("node_modules/") + "node_modules/".length);
      return {
        name,
        version: entry.version,
        license: entry.license ?? manifest.license ?? "see license file",
        url: repositoryUrl(repository) ?? `https://www.npmjs.com/package/${name}`,
        texts: licenseTexts(join(web, path)),
      };
    });
}

function byName(a, b) {
  return a.name.localeCompare(b.name) || a.version.localeCompare(b.version);
}

function table(components) {
  const rows = components.map((c) => `| [${c.name}](${c.url}) | ${c.version} | ${c.license} |`);
  return ["| Component | Version | License |", "| --- | --- | --- |", ...rows].join("\n");
}

function fullTexts(components) {
  const groups = new Map();
  for (const component of components) {
    const text = component.texts.join("\n\n") || `(No license file is packaged. Declared license: ${component.license}.)`;
    const key = createHash("sha256").update(text).digest("hex");
    if (!groups.has(key)) groups.set(key, { text, users: [] });
    groups.get(key).users.push(`${component.name} ${component.version} (${component.license})`);
  }
  const rule = "=".repeat(78);
  return [...groups.values()].map((g) => `${rule}\n${g.users.join("\n")}\n${rule}\n\n${g.text}\n`).join("\n");
}

const rust = rustComponents().sort(byName);
const web = webComponents().sort(byName);
const all = [...rust, ...web];

const unusual = all.filter((c) => !isPermissive(c.license));
if (unusual.length) {
  console.error("These components have a license outside the permissive set. Review them before shipping:");
  for (const c of unusual) console.error(`  ${c.name} ${c.version}: ${c.license}`);
  process.exit(1);
}

const page = `---
title: "Open-source licenses"
version: "${new Date().toISOString().slice(0, 10)}"
---

This service is built with open-source software. Each component below is used under the license shown, and remains
the property of its authors. The full license texts and copyright notices are in
[third-party-licenses.txt](/third-party-licenses.txt).

This list is generated from the dependency lockfiles by \`tools/third-party.mjs\`.

## Programs the server runs

These are separate programs that the server starts as needed. They are not part of the application's code.

| Program | Used for | License |
| --- | --- | --- |
| [TeX Live](https://tug.org/texlive/) (pdfTeX, latexmk, BibTeX and LaTeX packages) | Building PDFs | Free-software licenses, mainly LPPL 1.3c and GPL; see the [TeX Live licensing page](https://tug.org/texlive/copying.html) |
| [pandoc](https://pandoc.org/) | Converting papers to Word, OpenDocument, EPUB, HTML, Markdown, RTF and plain text | GPL-2.0-or-later |

## Fonts

The interface fonts are served from this site, not from a font service.

| Font | License |
| --- | --- |
| [Figtree](https://github.com/erikdkennedy/figtree) | SIL Open Font License 1.1 |
| [JetBrains Mono](https://github.com/JetBrains/JetBrainsMono) | SIL Open Font License 1.1 |

PDFs are set in Latin Modern (GUST Font License), which is part of TeX Live.

## Server components (${rust.length})

${table(rust)}

## Web interface components (${web.length})

${table(web)}
`;

writeFileSync(join(root, "legal", "licenses.md"), page);
const header = "Third-party software notices\n\nThe components below ship as part of this application.\n\n";
writeFileSync(join(root, "web", "public", "third-party-licenses.txt"), header + fullTexts(all));
console.log(`${rust.length} server components, ${web.length} web components; all licenses are in the permissive set.`);
