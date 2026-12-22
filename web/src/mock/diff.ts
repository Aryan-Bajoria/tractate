import type { DiffSegment } from "../lib/types";

const tokens = (text: string) => text.split(/(\s+)/).filter((t) => t !== "");

/** Word-level diff by longest common subsequence, after trimming what both ends share. */
export function wordDiff(a: string, b: string): DiffSegment[] {
  const x = tokens(a);
  const y = tokens(b);
  let start = 0;
  while (start < x.length && start < y.length && x[start] === y[start]) start++;
  let endX = x.length;
  let endY = y.length;
  while (endX > start && endY > start && x[endX - 1] === y[endY - 1]) {
    endX--;
    endY--;
  }
  const n = endX - start;
  const m = endY - start;
  const width = m + 1;
  const lcs = new Uint32Array((n + 1) * width);
  for (let i = n - 1; i >= 0; i--) {
    for (let j = m - 1; j >= 0; j--) {
      lcs[i * width + j] = x[start + i] === y[start + j]
        ? (lcs[(i + 1) * width + j + 1] as number) + 1
        : Math.max(lcs[(i + 1) * width + j] as number, lcs[i * width + j + 1] as number);
    }
  }
  const out: DiffSegment[] = [];
  const add = (op: DiffSegment["op"], text: string) => {
    const last = out[out.length - 1];
    if (last && last.op === op) last.text += text;
    else if (text) out.push({ op, text });
  };
  add("equal", x.slice(0, start).join(""));
  let i = 0;
  let j = 0;
  while (i < n || j < m) {
    if (i < n && j < m && x[start + i] === y[start + j]) {
      add("equal", x[start + i] as string);
      i++;
      j++;
    } else if (j < m && (i === n || (lcs[i * width + j + 1] as number) >= (lcs[(i + 1) * width + j] as number))) {
      add("insert", y[start + j++] as string);
    } else {
      add("delete", x[start + i++] as string);
    }
  }
  add("equal", x.slice(endX).join(""));
  return out;
}
