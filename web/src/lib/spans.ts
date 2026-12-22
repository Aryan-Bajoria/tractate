import type { Span } from "./types";

/** A run of text by one author, in UTF-16 code units, which is also how CodeMirror counts. */
export interface Range {
  from: number;
  to: number;
  author: number;
}

const isHigh = (c: number) => c >= 0xd800 && c <= 0xdbff;
const isLow = (c: number) => c >= 0xdc00 && c <= 0xdfff;

/** True when `pos` falls between the two halves of a surrogate pair. */
function splitsPair(text: string, pos: number): boolean {
  return pos > 0 && pos < text.length && isHigh(text.charCodeAt(pos - 1)) && isLow(text.charCodeAt(pos));
}

function push(out: Range[], from: number, to: number, author: number): void {
  if (to <= from) return;
  const last = out[out.length - 1];
  if (last && last.author === author && last.to === from) last.to = to;
  else out.push({ from, to, author });
}

/**
 * Converts server spans to ranges over `text`. Never throws: spans that run past
 * the end are cut, a total that falls short leaves the tail without an author,
 * malformed entries are skipped, and a boundary inside a surrogate pair moves past it.
 */
export function spansToRanges(spans: readonly Span[], text: string): Range[] {
  const out: Range[] = [];
  let nominal = 0;
  let pos = 0;
  for (const span of spans) {
    if (!Array.isArray(span)) continue;
    const [author, length] = span;
    if (!Number.isFinite(length) || length <= 0) continue;
    nominal += Math.floor(length);
    let to = Math.min(nominal, text.length);
    if (splitsPair(text, to)) to += 1;
    if (Number.isInteger(author)) push(out, pos, to, author);
    pos = Math.max(pos, to);
    if (pos >= text.length) break;
  }
  return out;
}

/** Inverse of spansToRanges for ranges that cover the text end to end. */
export function rangesToSpans(ranges: readonly Range[]): Span[] {
  return ranges.map((r) => [r.author, r.to - r.from]);
}

/** Replaces [from, to) with `insert` units written by `author`; surviving text keeps its author. */
export function applyChange(
  ranges: readonly Range[], from: number, to: number, insert: number, author: number,
): Range[] {
  const out: Range[] = [];
  const shift = insert - (to - from);
  let placed = false;
  const place = () => {
    if (!placed) push(out, from, from + insert, author);
    placed = true;
  };
  for (const r of ranges) {
    if (r.to <= from) {
      push(out, r.from, r.to, r.author);
      continue;
    }
    if (r.from < from) push(out, r.from, from, r.author);
    place();
    if (r.to > to) push(out, Math.max(r.from, to) + shift, r.to + shift, r.author);
  }
  place();
  return out;
}

/** The author of the character at `pos` (for a cursor at the very end, the last character). */
export function authorAt(ranges: readonly Range[], pos: number): number | null {
  let lo = 0;
  let hi = ranges.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const r = ranges[mid] as Range;
    if (pos < r.from) hi = mid - 1;
    else if (pos >= r.to) lo = mid + 1;
    else return r.author;
  }
  const last = ranges[ranges.length - 1];
  return last && pos === last.to ? last.author : null;
}

export interface Share {
  author: number;
  units: number;
  /** 0 to 1, of the whole text. */
  share: number;
}

/** How much of the text each author wrote, largest first. */
export function authorShares(ranges: readonly Range[], total: number): Share[] {
  const units = new Map<number, number>();
  for (const r of ranges) units.set(r.author, (units.get(r.author) ?? 0) + (r.to - r.from));
  return [...units]
    .map(([author, n]) => ({ author, units: n, share: total > 0 ? n / total : 0 }))
    .sort((a, b) => b.units - a.units || a.author - b.author);
}

export function formatShare(share: number): string {
  if (share <= 0) return "0%";
  if (share < 0.005) return "<1%";
  return `${Math.round(share * 100)}%`;
}

/** The smallest edit that turns `a` into `b`: replace a[from, toA) with b[from, toB). */
export function changedRange(a: string, b: string): { from: number; toA: number; toB: number } {
  const max = Math.min(a.length, b.length);
  let from = 0;
  while (from < max && a.charCodeAt(from) === b.charCodeAt(from)) from++;
  if (splitsPair(a, from) || splitsPair(b, from)) from--;
  let toA = a.length;
  let toB = b.length;
  while (toA > from && toB > from && a.charCodeAt(toA - 1) === b.charCodeAt(toB - 1)) {
    toA--;
    toB--;
  }
  if (splitsPair(a, toA) || splitsPair(b, toB)) {
    toA++;
    toB++;
  }
  return { from, toA, toB };
}
