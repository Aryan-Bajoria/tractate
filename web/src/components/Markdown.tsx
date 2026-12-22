import { parseBlocks, parseInline } from "../lib/markdown";

function Inline({ text }: { text: string }) {
  return parseInline(text).map((part, i) =>
    part.kind === "strong" ? <strong key={i}>{part.text}</strong>
      : part.kind === "em" ? <em key={i}>{part.text}</em>
      : part.kind === "code" ? <code key={i}>{part.text}</code>
      : part.text);
}

/** Renders a note as a document. Headings start at `baseLevel` so they nest under the page's own. */
export function Markdown({ source, baseLevel = 4 }: { source: string; baseLevel?: 3 | 4 }) {
  return (
    <div className="prose prose-sm">
      {parseBlocks(source).map((block, i) => {
        switch (block.kind) {
          case "heading": {
            const Tag = `h${Math.min(6, baseLevel + block.level - 1)}` as "h4";
            return <Tag key={i} className={block.level === 1 ? "!text-[1.0625rem]" : "!text-[0.9375rem]"}><Inline text={block.text} /></Tag>;
          }
          case "list": {
            const Tag = block.ordered ? "ol" : "ul";
            return <Tag key={i}>{block.items.map((item, j) => <li key={j}><Inline text={item} /></li>)}</Tag>;
          }
          case "quote":
            return <blockquote key={i}><Inline text={block.text} /></blockquote>;
          case "code":
            return <pre key={i} className="overflow-x-auto rounded-[0.3rem] bg-sunk p-3 font-mono text-[0.8125rem]">{block.text}</pre>;
          default:
            return <p key={i}><Inline text={block.text} /></p>;
        }
      })}
    </div>
  );
}
