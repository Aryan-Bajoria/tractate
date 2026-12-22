import type { AuthorStyle } from "../../lib/attribution";
import { authorShares, formatShare, type Range } from "../../lib/spans";
import { AuthorBadge } from "./AuthorBadge";

interface Props {
  ranges: readonly Range[];
  length: number;
  authors: Map<number, AuthorStyle>;
}

/** Who wrote how much of the text, with the marker each author has in the editor. */
export function Legend({ ranges, length, authors }: Props) {
  const shares = authorShares(ranges, length);
  return (
    <div className="border-b border-rule bg-paper px-3 py-2 text-sm">
      <ul aria-label="Authors of this text" className="flex max-h-24 flex-wrap gap-x-4 gap-y-1 overflow-y-auto">
        {shares.map((s) => (
          <li key={s.author} className="flex items-center gap-1.5">
            <AuthorBadge style={authors.get(s.author)} />
            <span className="text-ink-2" title={`${authors.get(s.author)?.line ?? ""} underline`}>{formatShare(s.share)}</span>
          </li>
        ))}
      </ul>
      <p className="mt-1.5 text-[0.8125rem] text-ink-2">
        Highlighted text is AI-generated. Check it before you rely on it.
      </p>
    </div>
  );
}
