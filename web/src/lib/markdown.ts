/** The small Markdown subset models tend to write notes in. Anything else stays as plain text. */
export type Block =
  | { kind: "heading"; level: 1 | 2 | 3; text: string }
  | { kind: "paragraph"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "quote"; text: string }
  | { kind: "code"; text: string };

export type Inline = { kind: "text" | "strong" | "em" | "code"; text: string };

const BULLET = /^\s*[-*+]\s+/;
const NUMBER = /^\s*\d+[.)]\s+/;

export function parseBlocks(source: string): Block[] {
  const blocks: Block[] = [];
  const lines = source.replace(/\r\n?/g, "\n").split("\n");
  let i = 0;
  const take = (test: (line: string) => boolean) => {
    const taken: string[] = [];
    while (i < lines.length && test(lines[i] as string)) taken.push(lines[i++] as string);
    return taken;
  };
  while (i < lines.length) {
    const line = lines[i] as string;
    const heading = /^(#{1,6})\s+(.*)$/.exec(line);
    if (line.trim() === "") {
      i++;
    } else if (line.startsWith("```")) {
      i++;
      blocks.push({ kind: "code", text: take((l) => !l.startsWith("```")).join("\n") });
      i++;
    } else if (heading) {
      blocks.push({ kind: "heading", level: Math.min(3, (heading[1] as string).length) as 1 | 2 | 3, text: heading[2] as string });
      i++;
    } else if (BULLET.test(line) || NUMBER.test(line)) {
      const marker = BULLET.test(line) ? BULLET : NUMBER;
      blocks.push({ kind: "list", ordered: marker === NUMBER, items: take((l) => marker.test(l)).map((l) => l.replace(marker, "")) });
    } else if (line.startsWith(">")) {
      blocks.push({ kind: "quote", text: take((l) => l.startsWith(">")).map((l) => l.replace(/^>\s?/, "")).join(" ") });
    } else {
      const stop = (l: string) => l.trim() === "" || /^#{1,6}\s/.test(l) || BULLET.test(l) || NUMBER.test(l) || l.startsWith(">") || l.startsWith("```");
      blocks.push({ kind: "paragraph", text: take((l) => !stop(l)).join(" ") });
    }
  }
  return blocks;
}

export function parseInline(text: string): Inline[] {
  const out: Inline[] = [];
  const pattern = /`([^`]+)`|\*\*([^*]+)\*\*|\*([^*\s][^*]*)\*/g;
  let last = 0;
  for (const m of text.matchAll(pattern)) {
    if (m.index > last) out.push({ kind: "text", text: text.slice(last, m.index) });
    if (m[1] !== undefined) out.push({ kind: "code", text: m[1] });
    else if (m[2] !== undefined) out.push({ kind: "strong", text: m[2] });
    else out.push({ kind: "em", text: m[3] as string });
    last = m.index + m[0].length;
  }
  if (last < text.length) out.push({ kind: "text", text: text.slice(last) });
  return out;
}
