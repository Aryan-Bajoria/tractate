import { useEffect, useImperativeHandle, useRef, type Ref } from "react";
import {
  Annotation, Compartment, EditorState, Facet, RangeSetBuilder, StateEffect, StateField, Transaction,
} from "@codemirror/state";
import {
  Decoration, EditorView, hoverTooltip, keymap, lineNumbers, type DecorationSet,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap } from "@codemirror/commands";
import { HighlightStyle, StreamLanguage, syntaxHighlighting } from "@codemirror/language";
import { openSearchPanel, search, searchKeymap } from "@codemirror/search";
import { stex } from "@codemirror/legacy-modes/mode/stex";
import { tags as t } from "@lezer/highlight";
import { UNSAVED_AUTHOR, isAi, type AuthorStyle } from "../../lib/attribution";
import { applyChange, authorAt, changedRange, type Range } from "../../lib/spans";

export interface CursorInfo {
  line: number;
  column: number;
  /** Author of the character at the cursor, or null where the text has no attribution. */
  author: number | null;
}

export interface EditorHandle {
  getText: () => string;
  /** Replaces the text with the server's, outside the undo history. `flash` marks the lines that changed. */
  reset: (text: string, ranges: Range[], flash?: boolean) => void;
  setRanges: (ranges: Range[]) => void;
  jumpToLine: (line: number) => void;
  openSearch: () => void;
  focus: () => void;
}

interface Props {
  ref?: Ref<EditorHandle>;
  label: string;
  initialText: string;
  initialRanges: Range[];
  authors: Map<number, AuthorStyle>;
  readOnly: boolean;
  onEdit?: () => void;
  onSave?: () => void;
  onCursor?: (info: CursorInfo) => void;
  onHover?: (author: number | null) => void;
  onRanges?: (ranges: Range[], length: number) => void;
}

const FRESH_MS = 2600;

const setRanges = StateEffect.define<Range[]>();
const setFresh = StateEffect.define<{ from: number; to: number } | null>();
/** Marks a transaction that adopts server text, as opposed to the person typing. */
const fromServer = Annotation.define<boolean>();

const rangesField = StateField.define<Range[]>({
  create: () => [],
  update(value, tr) {
    for (const e of tr.effects) if (e.is(setRanges)) return e.value;
    if (!tr.docChanged) return value;
    const changes: [from: number, to: number, inserted: number][] = [];
    tr.changes.iterChanges((fromA, toA, _fromB, _toB, inserted) => changes.push([fromA, toA, inserted.length]));
    // Positions refer to the old text, so apply from the end backwards.
    return changes.reduceRight((ranges, [from, to, n]) => applyChange(ranges, from, to, n, UNSAVED_AUTHOR), value);
  },
});

const authorsFacet = Facet.define<Map<number, AuthorStyle>, Map<number, AuthorStyle>>({
  combine: (values) => values[0] ?? new Map(),
});

const marks = new Map<string, Decoration>();
function mark(className: string): Decoration {
  let m = marks.get(className);
  if (!m) marks.set(className, (m = Decoration.mark({ class: className })));
  return m;
}

const attribution = EditorView.decorations.compute([rangesField, authorsFacet], (state) => {
  const authors = state.facet(authorsFacet);
  const builder = new RangeSetBuilder<Decoration>();
  for (const r of state.field(rangesField)) {
    const style = authors.get(r.author);
    if (style && r.to <= state.doc.length) builder.add(r.from, r.to, mark(style.className));
  }
  return builder.finish();
});

const freshLine = Decoration.line({ class: "cm-fresh" });
const freshField = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(set, tr) {
    let next = set.map(tr.changes);
    for (const e of tr.effects) {
      if (!e.is(setFresh)) continue;
      if (!e.value) {
        next = Decoration.none;
        continue;
      }
      const lines = [];
      const last = Math.min(e.value.to, tr.state.doc.length);
      for (let pos = e.value.from; pos <= last;) {
        const line = tr.state.doc.lineAt(pos);
        lines.push(freshLine.range(line.from));
        pos = line.to + 1;
      }
      next = Decoration.set(lines);
    }
    return next;
  },
  provide: (f) => EditorView.decorations.from(f),
});

const authorTooltip = hoverTooltip((view, pos) => {
  const style = view.state.facet(authorsFacet).get(authorAt(view.state.field(rangesField), pos) ?? NaN);
  if (!style) return null;
  return {
    pos,
    above: true,
    create: () => {
      const dom = document.createElement("div");
      dom.className = "px-2 py-1";
      dom.textContent = isAi(style.author) ? `${style.author.label} · AI-generated` : style.author.label;
      return { dom };
    },
  };
}, { hoverTime: 250 });

const highlight = syntaxHighlighting(HighlightStyle.define([
  { tag: [t.tagName, t.standard(t.variableName), t.typeName], class: "tok-command" },
  { tag: [t.keyword, t.special(t.variableName), t.number], class: "tok-math" },
  { tag: t.bracket, class: "tok-brace" },
  { tag: [t.atom, t.string, t.link], class: "tok-atom" },
  { tag: t.comment, class: "tok-comment" },
]));

const latex = StreamLanguage.define(stex);

/** Centres a position in the editor's own scroller. CodeMirror's scrollIntoView would also scroll the page under the workspace. */
function centre(view: EditorView, pos: number) {
  view.requestMeasure({
    read: () => view.lineBlockAt(Math.min(pos, view.state.doc.length)),
    write: (block) => {
      view.scrollDOM.scrollTop = block.top - (view.scrollDOM.clientHeight - block.height) / 2;
    },
  });
}

/** CodeMirror with per-author highlighting. The text is owned by the editor; the parent adopts server text through the handle. */
export function Editor(props: Props) {
  const { ref, readOnly, authors } = props;
  const host = useRef<HTMLDivElement>(null);
  const view = useRef<EditorView | null>(null);
  const live = useRef(props);
  const config = useRef({ readOnly: new Compartment(), authors: new Compartment() });
  const freshTimer = useRef(0);
  useEffect(() => {
    live.current = props;
  });

  useEffect(() => {
    if (!host.current) return;
    const compartments = config.current;
    const p = live.current;
    const report = (v: EditorView) => {
      const head = v.state.selection.main.head;
      const line = v.state.doc.lineAt(head);
      const ranges = v.state.field(rangesField);
      live.current.onCursor?.({ line: line.number, column: head - line.from + 1, author: authorAt(ranges, head) });
    };
    let hovered: number | null = null;
    const hover = (author: number | null) => {
      if (author !== hovered) live.current.onHover?.((hovered = author));
    };
    const created = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: p.initialText,
        extensions: [
          lineNumbers(),
          history(),
          latex,
          highlight,
          search(),
          EditorView.lineWrapping,
          rangesField.init(() => p.initialRanges),
          attribution,
          freshField,
          authorTooltip,
          compartments.authors.of(authorsFacet.of(p.authors)),
          compartments.readOnly.of(EditorState.readOnly.of(p.readOnly)),
          EditorView.contentAttributes.of({ "aria-label": p.label, spellcheck: "false" }),
          keymap.of([
            { key: "Mod-s", preventDefault: true, run: () => { live.current.onSave?.(); return true; } },
            ...defaultKeymap, ...historyKeymap, ...searchKeymap,
          ]),
          EditorView.domEventHandlers({
            mousemove: (e, v) => {
              const pos = v.posAtCoords({ x: e.clientX, y: e.clientY });
              hover(pos === null ? null : authorAt(v.state.field(rangesField), pos));
            },
            mouseleave: () => hover(null),
          }),
          EditorView.updateListener.of((u) => {
            const typed = u.docChanged && !u.transactions.some((tr) => tr.annotation(fromServer));
            if (typed) live.current.onEdit?.();
            const reattributed = u.startState.field(rangesField) !== u.state.field(rangesField);
            if (u.docChanged || u.selectionSet || reattributed) report(u.view);
            if (reattributed) live.current.onRanges?.(u.state.field(rangesField), u.state.doc.length);
          }),
        ],
      }),
    });
    view.current = created;
    report(created);
    p.onRanges?.(p.initialRanges, created.state.doc.length);
    return () => {
      window.clearTimeout(freshTimer.current);
      created.destroy();
      view.current = null;
    };
  }, []);

  useEffect(() => {
    view.current?.dispatch({
      effects: [
        config.current.readOnly.reconfigure(EditorState.readOnly.of(readOnly)),
        config.current.authors.reconfigure(authorsFacet.of(authors)),
      ],
    });
  }, [readOnly, authors]);

  useImperativeHandle(ref, () => ({
    getText: () => view.current?.state.doc.toString() ?? live.current.initialText,
    setRanges: (ranges) => view.current?.dispatch({ effects: setRanges.of(ranges) }),
    reset: (text, ranges, flash = false) => {
      const v = view.current;
      if (!v) return;
      const { from, toA, toB } = changedRange(v.state.doc.toString(), text);
      const changed = toA > from || toB > from;
      const effects: StateEffect<unknown>[] = [setRanges.of(ranges)];
      if (flash && changed) effects.push(setFresh.of({ from, to: toB }));
      v.dispatch({
        changes: { from, to: toA, insert: text.slice(from, toB) },
        effects,
        annotations: [fromServer.of(true), Transaction.addToHistory.of(false)],
      });
      if (flash && changed) {
        // Follow the models as they write, unless the person is reading with the cursor in the text.
        if (!v.hasFocus) centre(v, from);
        window.clearTimeout(freshTimer.current);
        freshTimer.current = window.setTimeout(() => view.current?.dispatch({ effects: setFresh.of(null) }), FRESH_MS);
      }
    },
    jumpToLine: (line) => {
      const v = view.current;
      if (!v) return;
      const at = v.state.doc.line(Math.min(Math.max(1, line), v.state.doc.lines));
      v.dispatch({ selection: { anchor: at.from } });
      centre(v, at.from);
      v.focus();
    },
    openSearch: () => { if (view.current) openSearchPanel(view.current); },
    focus: () => view.current?.focus(),
  }), []);

  return <div ref={host} className="h-full min-h-0 overflow-hidden" />;
}
