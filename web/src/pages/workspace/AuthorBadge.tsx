import type { AuthorStyle } from "../../lib/attribution";
import { AiTag } from "../../components/ui";

/** An author's name with the same highlight sample the editor uses, and an AI tag for models. */
export function AuthorBadge({ style, fallback = "Unknown author" }: { style: AuthorStyle | undefined; fallback?: string }) {
  if (!style) return <span className="text-ink-2">{fallback}</span>;
  const { author } = style;
  return (
    <span className="inline-flex min-w-0 items-center gap-1.5 align-baseline">
      <span aria-hidden="true" className={`${style.className} shrink-0 rounded-[2px] px-1 font-mono text-[0.6875rem] leading-[1.35]`}>Aa</span>
      <span className="min-w-0 font-[560] [overflow-wrap:anywhere]">{author.label}</span>
      {author.kind === "agent" && <AiTag />}
      {author.kind === "human" && <span className="tag">Person</span>}
      {author.kind === "system" && <span className="tag">Template</span>}
    </span>
  );
}
