import { describe, expect, it } from "vitest";
import {
  applyChange, authorAt, authorShares, changedRange, formatShare, rangesToSpans, spansToRanges, type Range,
} from "./spans";
import type { Span } from "./types";

describe("spansToRanges", () => {
  it("turns consecutive lengths into ranges", () => {
    expect(spansToRanges([[0, 3], [2, 4], [1, 1]], "abcdefgh")).toEqual([
      { from: 0, to: 3, author: 0 },
      { from: 3, to: 7, author: 2 },
      { from: 7, to: 8, author: 1 },
    ]);
  });

  it("merges neighbouring spans by the same author", () => {
    expect(spansToRanges([[1, 2], [1, 3], [2, 1]], "abcdef")).toEqual([
      { from: 0, to: 5, author: 1 },
      { from: 5, to: 6, author: 2 },
    ]);
  });

  it("counts astral characters as two UTF-16 units, like JavaScript strings do", () => {
    const text = "a𝒪b"; // length 4
    expect(text.length).toBe(4);
    const ranges = spansToRanges([[0, 1], [1, 2], [2, 1]], text);
    expect(ranges).toEqual([
      { from: 0, to: 1, author: 0 },
      { from: 1, to: 3, author: 1 },
      { from: 3, to: 4, author: 2 },
    ]);
    expect(text.slice(ranges[1]?.from, ranges[1]?.to)).toBe("𝒪");
  });

  it("never splits a surrogate pair, and keeps later boundaries where the server put them", () => {
    const text = "a𝒪bcd";
    const ranges = spansToRanges([[0, 2], [1, 2], [2, 2]], text);
    expect(ranges).toEqual([
      { from: 0, to: 3, author: 0 },
      { from: 3, to: 4, author: 1 },
      { from: 4, to: 6, author: 2 },
    ]);
  });

  it("leaves the tail without an author when the spans fall short", () => {
    expect(spansToRanges([[0, 2]], "abcdef")).toEqual([{ from: 0, to: 2, author: 0 }]);
  });

  it("cuts spans that run past the end of the text", () => {
    expect(spansToRanges([[0, 2], [1, 50], [2, 9]], "abcd")).toEqual([
      { from: 0, to: 2, author: 0 },
      { from: 2, to: 4, author: 1 },
    ]);
  });

  it("does not throw on malformed input", () => {
    const junk = [[0, -3], [1, Number.NaN], [2, 0], null, [3], [1.5, 2], [4, 2.9], [5, Infinity]] as unknown as Span[];
    expect(() => spansToRanges(junk, "abcdef")).not.toThrow();
    expect(spansToRanges(junk, "abcdef")).toEqual([{ from: 2, to: 4, author: 4 }]);
    expect(spansToRanges([], "abc")).toEqual([]);
    expect(spansToRanges([[0, 5]], "")).toEqual([]);
  });

  it("round-trips through rangesToSpans", () => {
    const spans: Span[] = [[0, 3], [2, 4], [1, 1]];
    expect(rangesToSpans(spansToRanges(spans, "abcdefgh"))).toEqual(spans);
  });
});

describe("applyChange", () => {
  const base: Range[] = [{ from: 0, to: 4, author: 1 }, { from: 4, to: 10, author: 2 }];

  it("inserts inside a range and keeps the surrounding author", () => {
    expect(applyChange(base, 2, 2, 3, 9)).toEqual([
      { from: 0, to: 2, author: 1 },
      { from: 2, to: 5, author: 9 },
      { from: 5, to: 7, author: 1 },
      { from: 7, to: 13, author: 2 },
    ]);
  });

  it("inserts at a boundary between two authors", () => {
    expect(applyChange(base, 4, 4, 1, 9)).toEqual([
      { from: 0, to: 4, author: 1 },
      { from: 4, to: 5, author: 9 },
      { from: 5, to: 11, author: 2 },
    ]);
  });

  it("appends at the very end", () => {
    expect(applyChange(base, 10, 10, 2, 9).at(-1)).toEqual({ from: 10, to: 12, author: 9 });
  });

  it("replaces text across ranges", () => {
    expect(applyChange(base, 3, 6, 1, 9)).toEqual([
      { from: 0, to: 3, author: 1 },
      { from: 3, to: 4, author: 9 },
      { from: 4, to: 8, author: 2 },
    ]);
  });

  it("deletes without leaving an empty range, and joins what the deletion brings together", () => {
    const three: Range[] = [{ from: 0, to: 2, author: 1 }, { from: 2, to: 4, author: 2 }, { from: 4, to: 6, author: 1 }];
    expect(applyChange(three, 2, 4, 0, 9)).toEqual([{ from: 0, to: 4, author: 1 }]);
  });

  it("extends a range when its own author types next to it", () => {
    expect(applyChange(base, 4, 4, 2, 1)).toEqual([{ from: 0, to: 6, author: 1 }, { from: 6, to: 12, author: 2 }]);
  });

  it("works on text that has no attribution yet", () => {
    expect(applyChange([], 0, 0, 5, 9)).toEqual([{ from: 0, to: 5, author: 9 }]);
  });
});

describe("authorAt", () => {
  const ranges: Range[] = [{ from: 0, to: 4, author: 1 }, { from: 6, to: 10, author: 2 }];

  it("finds the author of a position", () => {
    expect(authorAt(ranges, 0)).toBe(1);
    expect(authorAt(ranges, 3)).toBe(1);
    expect(authorAt(ranges, 6)).toBe(2);
  });

  it("returns null in a gap and treats the end of the text as its last character", () => {
    expect(authorAt(ranges, 5)).toBeNull();
    expect(authorAt(ranges, 10)).toBe(2);
    expect(authorAt(ranges, 11)).toBeNull();
    expect(authorAt([], 0)).toBeNull();
  });
});

describe("authorShares", () => {
  it("sums each author's text and sorts the largest first", () => {
    const ranges: Range[] = [
      { from: 0, to: 10, author: 1 }, { from: 10, to: 40, author: 2 }, { from: 40, to: 60, author: 1 }, { from: 60, to: 100, author: 0 },
    ];
    expect(authorShares(ranges, 100)).toEqual([
      { author: 0, units: 40, share: 0.4 },
      { author: 1, units: 30, share: 0.3 },
      { author: 2, units: 30, share: 0.3 },
    ]);
  });

  it("is a share of the whole text, so unattributed text lowers every share", () => {
    expect(authorShares([{ from: 0, to: 25, author: 1 }], 100)[0]?.share).toBe(0.25);
  });

  it("handles an empty text", () => {
    expect(authorShares([], 0)).toEqual([]);
  });

  it("formats shares for the legend", () => {
    expect(formatShare(0)).toBe("0%");
    expect(formatShare(0.001)).toBe("<1%");
    expect(formatShare(0.005)).toBe("1%");
    expect(formatShare(0.336)).toBe("34%");
    expect(formatShare(1)).toBe("100%");
  });
});

describe("changedRange", () => {
  it("finds an insertion, a deletion and a replacement", () => {
    expect(changedRange("hello world", "hello big world")).toEqual({ from: 6, toA: 6, toB: 10 });
    expect(changedRange("hello big world", "hello world")).toEqual({ from: 6, toA: 10, toB: 6 });
    expect(changedRange("abcXdef", "abcYYdef")).toEqual({ from: 3, toA: 4, toB: 5 });
  });

  it("reports nothing for equal strings", () => {
    const r = changedRange("same", "same");
    expect(r.toA - r.from).toBe(0);
    expect(r.toB - r.from).toBe(0);
  });

  it("keeps surrogate pairs whole", () => {
    const { from, toA, toB } = changedRange("x😀y", "x😁y");
    expect("x😀y".slice(from, toA)).toBe("😀");
    expect("x😁y".slice(from, toB)).toBe("😁");
  });
});
