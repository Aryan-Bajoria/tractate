import { authorStyles } from "../../lib/attribution";
import type { Author } from "../../lib/types";
import { AuthorBadge } from "../workspace/AuthorBadge";

const THESIS =
  "Replicated evidence supports the claim only in a narrow form, and the best-known critique narrows it further without defeating it.";

const AUTHORS: Author[] = [
  { idx: 1, kind: "agent", label: "Model A", model: null },
  { idx: 2, kind: "agent", label: "Model B", model: null },
  { idx: 3, kind: "human", label: "You", model: null },
];
const STYLES = authorStyles(AUTHORS);

const PASSAGES: [author: number, text: string][] = [
  [1, `\\section{Introduction}\nThis paper examines a single claim: \\emph{${THESIS}}`],
  [2, " We take the narrower reading as our starting point, because it is the version of the claim that can be checked against published evidence."],
  [3, " Section 5 sets out where that evidence stops."],
];

const LABEL = "text-[0.9375rem] font-[600]";

/** A thesis beside the start of a paper, marked the way the editor marks authors. Sample text, and labelled as such. */
export function Sample() {
  return (
    <div className="grid overflow-hidden rounded-[0.6rem] border border-rule lg:col-span-2 lg:grid-cols-subgrid">
      <figure className="bg-sunk p-5 sm:p-8">
        <figcaption className={LABEL}>You write the thesis</figcaption>
        <p className="mt-3 max-w-[26ch] text-[1.25rem] leading-[1.4] font-[480] sm:text-[1.4375rem]">{THESIS}</p>
      </figure>
      <figure className="min-w-0 border-t border-rule bg-paper p-5 sm:p-8 lg:border-t-0 lg:border-l lg:pl-10">
        <figcaption className={LABEL}>The models write the paper, and each passage shows its author</figcaption>
        <ul aria-label="Authors of the sample" className="mt-3 flex flex-wrap gap-x-4 gap-y-1 text-sm">
          {AUTHORS.map((a) => <li key={a.idx}><AuthorBadge style={STYLES.get(a.idx)} /></li>)}
        </ul>
        <p className="mt-3 font-mono text-[0.8125rem] leading-[1.75] whitespace-pre-wrap [overflow-wrap:anywhere]">
          {PASSAGES.map(([author, text]) => (
            <span key={author} className={STYLES.get(author)?.className}>
              <span className="sr-only"> [{STYLES.get(author)?.author.label}] </span>
              {text}
            </span>
          ))}
        </p>
        <p className="mt-4 text-sm text-ink-2">Sample text, written for this page. It is not the output of a run.</p>
      </figure>
    </div>
  );
}
