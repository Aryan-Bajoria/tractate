import type { Author } from "./types";

/** Local, unsaved typing is shown as the person's own text before the server assigns it an author. */
export const UNSAVED_AUTHOR = -1;

export const AGENT_COLOURS = 10;
export const LINE_STYLES = ["solid", "dashed", "dotted", "double", "wavy"] as const;

export interface AuthorStyle {
  author: Author;
  /** Classes that draw this author's highlight (see styles/app.css). */
  className: string;
  /** How the underline differs, in words, for the legend. */
  line: string;
}

const UNSAVED: Author = { idx: UNSAVED_AUTHOR, kind: "human", label: "You (not saved yet)", model: null };

/**
 * Gives every author a treatment that does not rely on colour alone. Agents take
 * palette slots in order of `idx`, so a paper's colours stay put as authors are added.
 * Past ten agents the colours repeat with the next underline style.
 */
export function authorStyles(authors: readonly Author[]): Map<number, AuthorStyle> {
  const styles = new Map<number, AuthorStyle>();
  styles.set(UNSAVED_AUTHOR, { author: UNSAVED, className: "attr attr-human", line: "solid dark" });
  let agent = 0;
  for (const author of [...authors].sort((a, b) => a.idx - b.idx)) {
    if (author.kind === "system") {
      styles.set(author.idx, { author, className: "attr attr-system", line: "hatched" });
    } else if (author.kind === "human") {
      styles.set(author.idx, { author, className: "attr attr-human", line: "solid dark" });
    } else {
      const colour = agent % AGENT_COLOURS;
      const line = (agent + Math.floor(agent / AGENT_COLOURS)) % LINE_STYLES.length;
      styles.set(author.idx, {
        author,
        className: `attr attr-c${colour} attr-l${line}`,
        line: LINE_STYLES[line] as string,
      });
      agent++;
    }
  }
  return styles;
}

export function isAi(author: Author | undefined): boolean {
  return author?.kind === "agent";
}
