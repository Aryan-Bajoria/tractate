import type { Connect, Plugin } from "vite";

// The in-browser mock (src/mock) cannot answer iframe and download navigations,
// so in mock mode the dev and preview servers answer those few URLs themselves.

function placeholderPdf(lines: string[]): Buffer {
  const text = lines.map((l) => `(${l.replace(/[\\()]/g, "\\$&")}) Tj T*`).join(" ");
  const content = `BT /F1 12 Tf 72 720 Td 18 TL ${text} ET`;
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R /Resources << /Font << /F1 5 0 R >> >> >>",
    `<< /Length ${content.length} >>\nstream\n${content}\nendstream`,
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
  ];
  let out = "%PDF-1.4\n";
  const offsets = objects.map((body, i) => {
    const at = out.length;
    out += `${i + 1} 0 obj\n${body}\nendobj\n`;
    return at;
  });
  const xref = out.length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  out += offsets.map((o) => `${String(o).padStart(10, "0")} 00000 n \n`).join("");
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R >>\nstartxref\n${xref}\n%%EOF\n`;
  return Buffer.from(out, "latin1");
}

const middleware: Connect.NextHandleFunction = (req, res, next) => {
  const url = new URL(req.url ?? "/", "http://mock.invalid");
  const send = (type: string, body: Buffer | string, filename?: string) => {
    res.statusCode = 200;
    res.setHeader("Content-Type", type);
    if (filename) res.setHeader("Content-Disposition", `attachment; filename="${filename}"`);
    res.end(body);
  };
  if (req.method !== "GET") return next();
  if (url.pathname === "/health") return send("application/json", '{"status":"ok"}');
  if (url.pathname === "/mock-analytics.js") return send("text/javascript", "window.mockAnalyticsLoaded = true;\n");
  if (/^\/api\/papers\/[^/]+\/pdf$/.test(url.pathname)) {
    const seq = url.searchParams.get("seq") ?? "head";
    return send(
      "application/pdf",
      placeholderPdf([
        "Mock PDF preview",
        `Version ${seq}`,
        "The development mock has no LaTeX engine.",
        "The real server renders the paper here.",
      ]),
    );
  }
  if (/^\/api\/papers\/[^/]+\/export$/.test(url.pathname)) {
    const format = (url.searchParams.get("format") ?? "txt").replace(/[^a-z]/g, "");
    return send("text/plain; charset=utf-8", `Mock export (${format}).\n`, `paper.${format}`);
  }
  if (url.pathname === "/api/me/export") {
    return send("application/json", '{"mock":true}\n', "account-export.json");
  }
  next();
};

export function mockDownloads(): Plugin {
  return {
    name: "mock-downloads",
    configureServer: (server) => void server.middlewares.use(middleware),
    configurePreviewServer: (server) => void server.middlewares.use(middleware),
  };
}
