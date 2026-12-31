import type { ExportFormat, PaperStatus } from "./types";

export const STATUS_LABEL: Record<PaperStatus, string> = {
  empty: "Not written yet",
  running: "Run in progress",
  ready: "Ready",
  failed: "Last run failed",
};

export const FORMAT_LABEL: Record<ExportFormat, string> = {
  pdf: "PDF",
  tex: "LaTeX source (.tex)",
  bib: "Bibliography (.bib)",
  zip: "Everything (.zip)",
  json: "JSON",
  docx: "Word (.docx)",
  odt: "OpenDocument (.odt)",
  html: "HTML",
  md: "Markdown (.md)",
  txt: "Plain text (.txt)",
  epub: "EPUB",
  rtf: "Rich text (.rtf)",
};
