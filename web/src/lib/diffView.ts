import type { DiffSegment } from "./types";

export type DiffPart =
  | { kind: "segment"; op: DiffSegment["op"]; text: string }
  | { kind: "gap"; text: string; words: number };

const countWords = (text: string) => text.split(/\s+/).filter(Boolean).length;

/** Cuts at whitespace so a context window never starts or ends mid-word. */
function head(text: string, max: number): number {
  if (text.length <= max) return text.length;
  const at = text.lastIndexOf(" ", max);
  return at > 0 ? at : max;
}

function tail(text: string, max: number): number {
  if (text.length <= max) return 0;
  const at = text.indexOf(" ", text.length - max);
  return at === -1 ? text.length - max : at;
}

/**
 * Folds long unchanged stretches so the changes are easy to find. An unchanged
 * segment longer than three contexts keeps `context` characters next to each
 * neighbouring change and turns the rest into a gap the reader can open.
 */
export function foldDiff(segments: readonly DiffSegment[], context = 240): DiffPart[] {
  const parts: DiffPart[] = [];
  segments.forEach((seg, i) => {
    if (seg.op !== "equal" || seg.text.length <= context * 3) {
      parts.push({ kind: "segment", op: seg.op, text: seg.text });
      return;
    }
    const start = i === 0 ? 0 : head(seg.text, context);
    const end = i === segments.length - 1 ? seg.text.length : tail(seg.text, context);
    if (start > 0) parts.push({ kind: "segment", op: "equal", text: seg.text.slice(0, start) });
    const hidden = seg.text.slice(start, end);
    parts.push({ kind: "gap", text: hidden, words: countWords(hidden) });
    if (end < seg.text.length) parts.push({ kind: "segment", op: "equal", text: seg.text.slice(end) });
  });
  return parts;
}

export function diffTotals(segments: readonly DiffSegment[]): { inserted: number; deleted: number } {
  let inserted = 0;
  let deleted = 0;
  for (const s of segments) {
    if (s.op === "insert") inserted += countWords(s.text);
    else if (s.op === "delete") deleted += countWords(s.text);
  }
  return { inserted, deleted };
}
