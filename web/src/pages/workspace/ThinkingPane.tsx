import { useId, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../lib/api";
import type { AuthorStyle } from "../../lib/attribution";
import { NOTE_KINDS, noteKindLabel } from "../../lib/describe";
import { formatDateTime } from "../../lib/format";
import { keys } from "../../lib/queries";
import type { Note, Section } from "../../lib/types";
import { Loading, Problem } from "../../components/ui";
import { Markdown } from "../../components/Markdown";
import { AuthorBadge } from "./AuthorBadge";

interface Props {
  paperId: string;
  authors: Map<number, AuthorStyle>;
  sections: Section[];
}

const WHOLE_PAPER = "__whole_paper__";

export function ThinkingPane({ paperId, authors, sections }: Props) {
  const id = useId();
  const notes = useQuery({ queryKey: keys.notes(paperId), queryFn: () => api.notes(paperId) });
  const [author, setAuthor] = useState("all");
  const [section, setSection] = useState("all");
  if (notes.isPending) return <Loading label="Loading notes" />;
  if (notes.isError) return <Problem error={notes.error} onRetry={() => void notes.refetch()} />;

  const all = notes.data;
  if (all.length === 0) {
    return (
      <p className="p-5 text-ink-2">
        No notes yet. During a run the models' position memos, critiques, plans and reviews appear here as they are written.
      </p>
    );
  }
  const titleOf = (slug: string) => sections.find((s) => s.slug === slug)?.title ?? slug;
  const noteAuthors = [...new Set(all.map((n) => n.author))].sort((a, b) => a - b);
  const noteSections = [...new Set(all.map((n) => n.section ?? WHOLE_PAPER))];
  const shown = all.filter((n) =>
    (author === "all" || n.author === Number(author)) && (section === "all" || (n.section ?? WHOLE_PAPER) === section));
  const groups = NOTE_KINDS
    .map(([kind, , plural]) => ({ kind, plural, notes: shown.filter((n) => n.kind === kind) }))
    .filter((g) => g.notes.length > 0);

  return (
    <div className="p-4 sm:p-5">
      <div className="mb-4 flex flex-wrap items-end gap-3">
        <div className="grid gap-1">
          <label htmlFor={`${id}-author`} className="text-sm text-ink-2">Author</label>
          <select id={`${id}-author`} className="input input-sm" value={author} onChange={(e) => setAuthor(e.target.value)}>
            <option value="all">All authors</option>
            {noteAuthors.map((a) => <option key={a} value={a}>{authors.get(a)?.author.label ?? `Author ${a}`}</option>)}
          </select>
        </div>
        <div className="grid gap-1">
          <label htmlFor={`${id}-section`} className="text-sm text-ink-2">Section</label>
          <select id={`${id}-section`} className="input input-sm" value={section} onChange={(e) => setSection(e.target.value)}>
            <option value="all">All sections</option>
            {noteSections.map((s) => <option key={s} value={s}>{s === WHOLE_PAPER ? "Whole paper" : titleOf(s)}</option>)}
          </select>
        </div>
        <p role="status" className="pb-1 text-sm text-ink-2">
          {shown.length === all.length ? `${all.length} notes` : `${shown.length} of ${all.length} notes`}
        </p>
      </div>

      {groups.length > 1 && (
        <nav aria-label="Kinds of note" className="mb-5 flex flex-wrap gap-x-4 gap-y-1 text-[0.9375rem]">
          {groups.map((g) => <a key={g.kind} href={`#${id}-${g.kind}`} className="flex min-h-6 items-center">{g.plural} ({g.notes.length})</a>)}
        </nav>
      )}
      {groups.length === 0 && <p className="text-ink-2">No notes match these filters.</p>}

      <div className="grid gap-8">
        {groups.map((g) => (
          <section key={g.kind} aria-labelledby={`${id}-${g.kind}`}>
            <h3 id={`${id}-${g.kind}`} tabIndex={-1} className="mb-3 border-b border-rule pb-1.5 text-lg">{g.plural}</h3>
            <div className="grid gap-6">
              {g.notes.map((n) => <NoteCard key={n.id} note={n} authors={authors} sectionTitle={n.section ? titleOf(n.section) : null} />)}
            </div>
          </section>
        ))}
      </div>
    </div>
  );
}

function NoteCard({ note, authors, sectionTitle }: { note: Note; authors: Map<number, AuthorStyle>; sectionTitle: string | null }) {
  return (
    <article className="max-w-[68ch]">
      <header className="mb-2 grid gap-0.5">
        <p className="text-sm text-ink-2">
          {noteKindLabel(note.kind)}{sectionTitle ? ` on ${sectionTitle}` : ""} · <time dateTime={note.created_at}>{formatDateTime(note.created_at)}</time>
        </p>
        <p><AuthorBadge style={authors.get(note.author)} fallback={`Author ${note.author}`} /></p>
      </header>
      <Markdown source={note.content} />
    </article>
  );
}
