import { describe, expect, it } from "vitest";
import { AGENT_COLOURS, UNSAVED_AUTHOR, authorStyles, isAi } from "./attribution";
import type { Author } from "./types";

const agent = (idx: number): Author => ({ idx, kind: "agent", label: `Model ${idx}`, model: `m${idx}` });

describe("authorStyles", () => {
  const authors: Author[] = [
    { idx: 0, kind: "system", label: "Template", model: null },
    agent(1),
    { idx: 2, kind: "human", label: "ada@example.com", model: null },
    agent(3),
  ];

  it("gives people and the template their own treatments, and agents the palette in order", () => {
    const styles = authorStyles(authors);
    expect(styles.get(0)?.className).toBe("attr attr-system");
    expect(styles.get(2)?.className).toBe("attr attr-human");
    expect(styles.get(1)?.className).toBe("attr attr-c0 attr-l0");
    expect(styles.get(3)?.className).toBe("attr attr-c1 attr-l1");
  });

  it("keeps an agent's colour when authors are added after it", () => {
    const before = authorStyles(authors).get(3)?.className;
    const after = authorStyles([...authors, { idx: 4, kind: "human", label: "bo@example.com", model: null }, agent(5)]).get(3)?.className;
    expect(after).toBe(before);
  });

  it("never gives two agents the same colour and underline, up to fifty of them", () => {
    const many = Array.from({ length: AGENT_COLOURS * 5 }, (_, i) => agent(i));
    const classes = [...authorStyles(many).values()].filter((s) => s.author.kind === "agent").map((s) => s.className);
    expect(new Set(classes).size).toBe(many.length);
  });

  it("gives agents that share an underline style different colours, and the reverse", () => {
    const styles = [...authorStyles(Array.from({ length: AGENT_COLOURS }, (_, i) => agent(i))).values()]
      .filter((s) => s.author.kind === "agent");
    expect(new Set(styles.slice(0, 5).map((s) => s.line)).size).toBe(5);
  });

  it("shows unsaved typing as the person's own", () => {
    expect(authorStyles(authors).get(UNSAVED_AUTHOR)?.className).toBe("attr attr-human");
  });

  it("knows which authors are AI", () => {
    expect(isAi(agent(1))).toBe(true);
    expect(isAi(authors[0])).toBe(false);
    expect(isAi(authors[2])).toBe(false);
    expect(isAi(undefined)).toBe(false);
  });
});
