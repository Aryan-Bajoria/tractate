import type { AcceptedDocument, ExportFormat, PaperStatus } from "./types";

export const STATUS_LABEL: Record<PaperStatus, string> = {
  empty: "Not written yet",
  running: "Run in progress",
  ready: "Ready",
  failed: "Last run failed",
};

const DOCUMENT: Record<AcceptedDocument, { slug: string; title: string }> = {
  terms: { slug: "terms", title: "Terms of Service" },
  privacy: { slug: "privacy", title: "Privacy Policy" },
};

/** The documents a person has to agree to again, in a fixed order. */
export const changedDocuments = (kinds: AcceptedDocument[]) =>
  (Object.keys(DOCUMENT) as AcceptedDocument[]).filter((k) => kinds.includes(k)).map((k) => DOCUMENT[k]);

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
