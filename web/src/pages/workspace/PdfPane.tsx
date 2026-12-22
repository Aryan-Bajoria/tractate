import { useEffect, useState } from "react";
import { useMutation } from "@tanstack/react-query";
import { api, urls } from "../../lib/api";
import type { CompileResult, VersionFull } from "../../lib/types";
import { ErrorNote } from "../../components/ui";

interface Props {
  paperId: string;
  head: VersionFull;
  /** A run is active: the head moves every few seconds, so do not recompile on each change. */
  running: boolean;
  engine: string | null;
  onJumpToLine: (line: number) => void;
}

interface Compiled {
  result: CompileResult;
  tex: string;
  bib: string;
  /** Changes on every compile so the frame reloads even when the version number is the same. */
  stamp: number;
}

export function PdfPane({ paperId, head, running, engine, onJumpToLine }: Props) {
  const [compiled, setCompiled] = useState<Compiled | null>(null);
  const compile = useMutation({
    mutationFn: (v: VersionFull) => api.compile(paperId, v.seq).then((result) => ({ result, tex: v.tex, bib: v.bib, stamp: Date.now() })),
    onSuccess: setCompiled,
  });
  const { mutate, isPending, isError } = compile;
  const compiledSeq = compiled?.result.seq;

  useEffect(() => {
    if (engine && !running && !isPending && !isError && compiledSeq !== head.seq) mutate(head);
  }, [engine, running, isPending, isError, compiledSeq, head, mutate]);

  if (!engine) {
    return (
      <div className="grid max-w-prose gap-3 p-5">
        <h3 className="text-base">This server cannot render PDFs</h3>
        <p>It has no LaTeX engine it can run safely. You can still download the source and compile it yourself.</p>
        <p><a className="btn" href={urls.exportPaper(paperId, "tex")} download>Download the .tex file</a></p>
      </div>
    );
  }

  const outdated = compiled !== null && (compiled.tex !== head.tex || compiled.bib !== head.bib);
  const result = compiled?.result;
  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-b border-rule px-3 py-1.5 text-sm">
        <button type="button" className="btn btn-sm" disabled={isPending} onClick={() => mutate(head)}>
          {isPending ? "Compiling…" : "Recompile"}
        </button>
        <p role="status" className="text-ink-2">
          {isPending ? `Compiling version ${head.seq}`
            : !result ? (running ? "The preview is made when the run finishes. Recompile to see the text so far." : "")
            : outdated ? (running
              ? `Showing version ${result.seq}. The run is still writing; recompile to see the text so far.`
              : `Showing an older state of version ${result.seq}. The text has changed since; recompile to update.`)
            : result.ok ? `Version ${result.seq}, compiled in ${(result.ms / 1000).toFixed(1)} s`
            : `Version ${result.seq} did not compile`}
        </p>
        {result?.ok && (
          <a className="ml-auto" href={urls.pdf(paperId, result.seq)} target="_blank" rel="noopener">
            Open the PDF in a new tab
          </a>
        )}
      </div>
      <ErrorNote error={compile.error} className="m-3" />
      {result?.ok && (
        <iframe
          key={compiled?.stamp}
          title="PDF preview of the paper"
          src={urls.pdf(paperId, result.seq)}
          className="min-h-0 w-full grow bg-sunk"
        />
      )}
      {result && !result.ok && (
        <div className="min-h-0 grow overflow-y-auto p-4">
          <h3 className="text-base">The paper did not compile</h3>
          <p className="mt-1 text-[0.9375rem] text-ink-2">
            {result.errors.length === 1 ? "The engine reported 1 error." : `The engine reported ${result.errors.length} errors.`}{" "}
            Select one to go to its line.
          </p>
          <ol className="mt-3 grid gap-1.5">
            {result.errors.map((e, i) => (
              <li key={i}>
                {e.line === null ? (
                  <p className="note note-bad">{e.message}</p>
                ) : (
                  <button type="button" className="note note-bad w-full text-left hover:underline" onClick={() => onJumpToLine(e.line as number)}>
                    <span className="font-[650]">Line {e.line}.</span> {e.message}
                  </button>
                )}
              </li>
            ))}
          </ol>
          {result.log && (
            <details className="mt-4">
              <summary className="min-h-6 text-[0.9375rem] font-[560]">Engine log</summary>
              <pre className="mt-2 max-h-80 overflow-auto rounded-[0.3rem] bg-sunk p-3 font-mono text-[0.8125rem] whitespace-pre-wrap">{result.log}</pre>
            </details>
          )}
        </div>
      )}
    </div>
  );
}
