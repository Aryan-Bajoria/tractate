import type { IterateRunRequest, ModelEntry, Run, WriteRunRequest } from "../lib/types";
import { addNote, commit, db, emit, head, parseSections, save, touch, type MockPaper } from "./db";
import { ABSTRACT, BRIEF, CRITIQUE, EDITORIAL, POSITION, SECTIONS, SOURCES, bibtex, escapeTex } from "./fixtures";

interface Step {
  at: number;
  run: () => void;
}

/** Scripted time runs this many times faster than real time (tests set it to finish quickly). */
const speed = () => Math.max(0.1, Number(localStorage.getItem("mock:speed")) || 1);

const timers = new Map<string, number[]>();

function allModels(): ModelEntry[] {
  return db.providers.flatMap((p) => p.models);
}

/** Finds or adds the paper author that stands for a model. */
function authorFor(p: MockPaper, model: ModelEntry): number {
  const found = p.authors.find((a) => a.kind === "agent" && a.label === model.label && a.model === model.model);
  if (found) return found.idx;
  const idx = p.authors.length;
  p.authors.push({ idx, kind: "agent", label: model.label, model: model.model });
  return idx;
}

function build(p: MockPaper, run: Run): Step[] {
  const steps: Step[] = [];
  let t = 0;
  const at = (delay: number, fn: () => void) => {
    t += delay;
    steps.push({ at: t, run: fn });
  };
  const ev = (...args: Parameters<typeof emit> extends [MockPaper, string, ...infer R] ? R : never) =>
    emit(p, run.id, ...args);
  const usage = (words: number) => ({
    input_tokens: 900 + words * 3,
    output_tokens: Math.round(words * 1.4),
    ms: 600 + words * 9,
  });
  const done = (author: number, task: string, words: number, section?: string) => {
    const u = usage(words);
    run.usage = {
      input_tokens: run.usage.input_tokens + u.input_tokens,
      output_tokens: run.usage.output_tokens + u.output_tokens,
    };
    ev("agent.completed", author, { task, ...(section ? { section } : {}), ...u });
  };
  const phase = (id: string, label: string) => {
    at(200, () => {
      run.phase = id;
      ev("phase.started", null, { phase: id, label });
    });
  };
  const endPhase = (id: string) => at(150, () => ev("phase.completed", null, { phase: id }));
  const finish = (failed?: string) => {
    at(300, () => {
      run.status = failed ? "failed" : "succeeded";
      run.error = failed ?? null;
      run.phase = null;
      run.finished_at = new Date().toISOString();
      p.playing = null;
      const h = head(p);
      if (failed) {
        p.summary = { ...p.summary, status: "failed" };
        ev("run.failed", null, { error: failed });
      } else {
        p.summary = { ...p.summary, status: "ready", ...(run.kind === "write" ? { final_seq: h.seq } : {}) };
        ev("run.completed", null, {
          seq: h.seq,
          words: h.words,
          citations: p.sources.filter((s) => s.cited).length,
          versions: p.versions.filter((v) => v.run_id === run.id).length,
        });
      }
      touch(p);
    });
  };

  const config = run.config;
  const models = config.models
    .map((id) => allModels().find((m) => m.id === id))
    .filter((m): m is ModelEntry => m !== undefined);
  const authors = models.map((m) => authorFor(p, m));
  const pick = (i: number) => authors[i % authors.length] as number;
  const labelOf = (author: number) => p.authors[author]?.label ?? "Model";

  at(0, () => {
    run.status = "running";
    run.started_at = new Date().toISOString();
    p.summary = { ...p.summary, status: "running" };
    ev("run.started", null, { kind: run.kind, models: models.map((m) => m.label) });
  });

  if (config.kind === "iterate") {
    buildIterate(config);
    finish();
    return steps;
  }
  buildWrite(config);
  return steps;

  function buildWrite(c: WriteRunRequest) {
    const lead = authors[Math.max(0, models.findIndex((m) => m.id === c.lead))] as number;
    const rounds = c.depth === "deep" ? 2 : c.depth === "standard" ? 1 : 0;

    phase("deliberate", "Deliberate");
    at(200, () => authors.forEach((a) => ev("agent.started", a, { task: "position" })));
    authors.forEach((a) => at(450, () => {
      addNote(p, run.id, "position", a, null, POSITION(labelOf(a), p.summary.thesis));
      done(a, "position", 180);
    }));
    if (rounds > 0) {
      at(200, () => authors.forEach((a) => ev("agent.started", a, { task: "critique" })));
      authors.forEach((a) => at(350, () => {
        addNote(p, run.id, "critique", a, null, CRITIQUE(labelOf(a)));
        done(a, "critique", 90);
      }));
    }
    at(200, () => ev("agent.started", lead, { task: "brief" }));
    at(700, () => {
      addNote(p, run.id, "brief", lead, null, BRIEF);
      done(lead, "brief", 120);
    });
    endPhase("deliberate");

    if (c.research) {
      phase("research", "Research");
      at(200, () => ev("agent.started", lead, { task: "search" }));
      at(500, () => {
        p.sources = SOURCES.slice(0, 5);
        ev("sources.added", null, { added: 5, total: 5 });
      });
      at(500, () => {
        p.sources = SOURCES.slice();
        ev("sources.added", null, { added: SOURCES.length - 5, total: SOURCES.length });
        commit(p, lead, "agent", `Add ${SOURCES.length} sources to references.bib`, run.id, { bib: bibtex(SOURCES) });
        done(lead, "search", 60);
      });
      endPhase("research");
    }

    phase("outline", "Outline");
    at(200, () => ev("agent.started", lead, { task: "outline" }));
    at(700, () => {
      const outline = SECTIONS
        .map((s) => `\\section{${s.title}}\\label{sec:${s.slug}}\n% PLAN ${s.slug}: ${s.plan}\n`)
        .join("\n");
      commit(p, lead, "agent", "Outline the paper", run.id, { edits: [{ find: "% SECTIONS\n", replace: outline }] });
      done(lead, "outline", 80);
    });
    endPhase("outline");

    phase("draft", "Draft");
    at(200, () => SECTIONS.forEach((s, i) =>
      ev("agent.started", pick(i), { task: "draft", section: s.slug, title: s.title })));
    SECTIONS.forEach((s, i) => at(650, () => {
      const author = pick(i);
      if (i === 2 && p.summary.thesis.includes("[fail]")) {
        ev("agent.failed", author, { task: "draft", section: s.slug, error: "The provider answered 401 Unauthorized." });
        return;
      }
      addNote(p, run.id, "plan", author, s.slug, s.plan);
      const cites = c.research ? s.body : s.body.replace(/ ?\\cite\{[^}]*\}/g, "");
      const body = cites.replace("THESIS", escapeTex(p.summary.thesis));
      commit(p, author, "agent", `Draft ${s.title}`, run.id, {
        edits: [{ find: `% PLAN ${s.slug}: ${s.plan}\n`, replace: `${body}\n` }],
      });
      done(author, "draft", 140, s.slug);
    }));
    if (p.summary.thesis.includes("[fail]")) {
      finish("A model could not be reached: the provider answered 401 Unauthorized. Check the API key in model settings.");
      return;
    }
    endPhase("draft");

    for (let round = 0; round < rounds; round++) {
      if (round === 0) phase("review", "Review");
      at(200, () => SECTIONS.forEach((s, i) =>
        ev("agent.started", pick(i + 1 + round), { task: "review", section: s.slug, title: s.title })));
      SECTIONS.forEach((s, i) => at(420, () => {
        const reviewer = pick(i + 1 + round);
        addNote(p, run.id, "review", reviewer, s.slug, round === 0 ? s.review : "Second reading: the requested change was made. No further changes.");
        if (round === 0) {
          commit(p, reviewer, "agent", `Revise ${s.title} after review`, run.id, {
            edits: [{ find: s.revise[0], replace: s.revise[1] }],
          });
        }
        done(reviewer, "review", 70, s.slug);
      }));
    }
    if (rounds > 0) endPhase("review");
    if (c.depth === "deep" && c.research) {
      at(300, () => ev("sources.added", null, { added: 0, total: SOURCES.length }));
    }

    phase("integrate", "Integrate");
    at(200, () => ev("agent.started", lead, { task: "integrate" }));
    at(600, () => commit(p, lead, "agent", "Write the abstract", run.id, {
      edits: [{ find: "% The abstract is written once the sections are integrated.", replace: ABSTRACT }],
    }));
    at(600, () => {
      commit(p, lead, "agent", "Integrate sections and unify wording", run.id, {
        edits: [
          { find: "Applying the first pass leaves", replace: "We now apply the three passes in turn. The first pass leaves" },
          { find: "Three limits apply.", replace: "Three limits apply to the analysis above." },
        ],
      });
      addNote(p, run.id, "editorial", lead, null, EDITORIAL);
      done(lead, "integrate", 260);
    });
    endPhase("integrate");

    phase("finalise", "Finalise");
    at(400, () => ev("compile.completed", null, { ok: true, errors: [] }));
    at(400, () => commit(p, lead, "agent", "Final version", run.id, {
      edits: [{
        find: "\\bibliographystyle{plainnat}",
        replace: "\\section*{Disclosure}\nThis paper was written by AI models and has not been checked by a person.\n\n\\bibliographystyle{plainnat}",
      }],
    }));
    endPhase("finalise");
    finish();
  }

  function buildIterate(c: IterateRunRequest) {
    const section = parseSections(head(p).tex).find((s) => s.slug === c.target);
    const title = c.target === "paper" ? "the paper" : section?.title ?? c.target;
    const writer = pick(0);
    const second = pick(1);
    const target = { section: c.target, ...(section ? { title: section.title } : {}) };
    const addition = `Revised in response to the instruction: ${escapeTex(c.instruction.trim()) || "none given"}.\n\n`;
    const revised = () => {
      const tex = head(p).tex;
      const label = tex.indexOf(`\\label{sec:${c.target}}`);
      const stops = label === -1
        ? [tex.indexOf("\\end{abstract}")]
        : [tex.indexOf("\\section", label), tex.indexOf("\\bibliographystyle", label)];
      const at = Math.min(...stops.filter((i) => i !== -1), tex.length);
      return tex.slice(0, at) + addition + tex.slice(at);
    };

    phase("revise", c.strategy === "debate" ? "Debate" : c.strategy === "critique" ? "Critique and revise" : "Revise");
    if (c.strategy === "critique") {
      at(200, () => ev("agent.started", second, { task: "review", ...target }));
      at(700, () => {
        addNote(p, run.id, "review", second, c.target, `Reviewed ${title} against the instruction.\n\n**Requested change.** ${c.instruction}`);
        done(second, "review", 60, c.target);
      });
    }
    if (c.strategy === "debate") {
      at(200, () => authors.forEach((a) => ev("agent.started", a, { task: "rewrite", ...target })));
      authors.forEach((a) => at(450, () => {
        addNote(p, run.id, "position", a, c.target, `A candidate rewrite of ${title} by ${labelOf(a)}.\n\n${addition.trim()}`);
        done(a, "rewrite", 120, c.target);
      }));
      at(200, () => ev("agent.started", writer, { task: "merge", ...target }));
    } else {
      at(200, () => ev("agent.started", writer, { task: "revise", ...target }));
    }
    at(900, () => {
      commit(p, writer, "agent", `Revise ${title}: ${c.instruction.slice(0, 60)}`, run.id, { tex: revised() });
      done(writer, c.strategy === "debate" ? "merge" : "revise", 110, c.target);
    });
    endPhase("revise");
    at(300, () => ev("compile.completed", null, { ok: true, errors: [] }));
  }
}

/** Starts, or after a page reload resumes, the scripted run. */
export function play(p: MockPaper, run: Run): void {
  const steps = build(p, run);
  const state = p.playing ?? (p.playing = { runId: run.id, startedAt: Date.now(), done: 0 });
  save();
  const ids = steps.slice(state.done).map((step) =>
    window.setTimeout(() => {
      state.done++;
      step.run();
      save();
    }, Math.max(0, state.startedAt + step.at / speed() - Date.now())));
  timers.set(run.id, ids);
}

export function stop(runId: string): void {
  timers.get(runId)?.forEach((id) => window.clearTimeout(id));
  timers.delete(runId);
}

export function resumeAll(): void {
  for (const p of db.papers) {
    const run = p.playing && p.runs.find((r) => r.id === p.playing?.runId);
    if (run) play(p, run);
  }
}
