import { useEffect, type ReactNode } from "react";
import { Link } from "react-router";
import { joinList } from "../../lib/format";
import { FORMAT_LABEL } from "../../lib/labels";
import { useBrand, useConfig } from "../../lib/queries";
import historyShot from "../../assets/landing/history.png";
import sourceShot from "../../assets/landing/source.png";
import thinkingShot from "../../assets/landing/thinking.png";
import workspaceShot from "../../assets/landing/workspace.png";
import { Sample } from "./Sample";

const WRAP = "mx-auto w-full max-w-[78rem] px-4 sm:px-8";
const H2 = "text-[clamp(1.6rem,2.6vw,2.25rem)] font-[600] leading-[1.12] tracking-[-0.012em]";
const BODY = "grid max-w-[34rem] gap-3 text-[1.0625rem] leading-[1.55]";
const CAPTION = "Screenshot of the interface with sample text and placeholder sources made for this page. It is not the output of a run.";

const INDEX_NAME: Record<string, string> = { openalex: "OpenAlex", crossref: "Crossref", arxiv: "arXiv" };

const steps = (indexes: string): [name: string, what: string][] => [
  ["Think", "Each model reads the thesis and writes down its own position."],
  ["Criticise", "The models criticise each other’s reading."],
  ["Brief", "A lead model turns the positions and the criticism into a brief."],
  ["Search", `The app searches ${indexes} for sources.`],
  ["Outline", "The models outline the paper."],
  ["Draft", "They draft the sections in parallel."],
  ["Review", "They review each other’s sections."],
  ["Revise", "Each section is revised after its review."],
  ["Integrate", "One model joins the sections into a single paper."],
  ["Compile", "The LaTeX is compiled to a PDF with a bibliography."],
];

function Actions({ signup }: { signup: boolean }) {
  return (
    <div className="flex flex-wrap items-center gap-3">
      {signup && <Link to="/register" className="btn btn-primary btn-lg">Create account</Link>}
      <Link to="/login" className={`btn btn-lg ${signup ? "" : "btn-primary"}`}>Log in</Link>
      {!signup && <p className="basis-full text-[0.9375rem]">This server is not accepting new accounts.</p>}
    </div>
  );
}

interface ShotProps {
  src: string;
  width: number;
  height: number;
  alt: string;
  /** A picture of the whole workspace: a phone needs a larger scale to read it. */
  wide?: boolean;
  dark?: boolean;
}

/** A picture of the product. A phone shows its top left corner at a readable size instead of the whole. */
function Shot({ src, width, height, alt, wide, dark }: ShotProps) {
  return (
    <figure className="min-w-0">
      <div className={`flex overflow-hidden rounded-[0.6rem] border max-sm:max-h-[25rem] ${dark ? "border-edge" : "border-rule"}`}>
        <img
          src={src} width={width} height={height} alt={alt} loading="lazy" decoding="async"
          className={`h-auto w-full max-sm:max-w-none max-sm:shrink-0 max-sm:self-start ${wide ? "max-sm:w-[64rem]" : "max-sm:w-[34rem]"}`}
        />
      </div>
      <figcaption className={`mt-2 text-sm ${dark ? "text-rule" : "text-ink-2"}`}>{CAPTION}</figcaption>
    </figure>
  );
}

function Feature({ title, children, flip, shot }: { title: string; children: ReactNode; flip?: boolean; shot: ShotProps }) {
  return (
    <section className={`${WRAP} grid items-center gap-x-12 gap-y-7 py-12 lg:py-20 ${flip ? "lg:grid-cols-[5fr_3fr]" : "lg:grid-cols-[3fr_5fr]"}`}>
      <div className={flip ? "lg:col-start-2 lg:row-start-1" : ""}>
        <h2 className={H2}>{title}</h2>
        <div className={`${BODY} mt-4`}>{children}</div>
      </div>
      <Shot {...shot} />
    </section>
  );
}

function Facts({ title, rows }: { title: string; rows: [term: string, detail: ReactNode][] }) {
  return (
    <section className={`${WRAP} grid gap-x-12 gap-y-6 py-12 lg:grid-cols-[3fr_5fr] lg:py-20`}>
      <h2 className={H2}>{title}</h2>
      <dl className="grid gap-x-8 gap-y-5 text-[1.0625rem] leading-[1.55] sm:grid-cols-[11rem_1fr]">
        {rows.map(([term, detail]) => (
          <div key={term} className="grid gap-1 sm:col-span-2 sm:grid-cols-subgrid">
            <dt className="font-[600]">{term}</dt>
            <dd className="max-w-[34rem]">{detail}</dd>
          </div>
        ))}
      </dl>
    </section>
  );
}

/** The public start page: what the product does, what it cannot do, and the way in. */
export function Landing() {
  const brand = useBrand();
  const config = useConfig().data;
  const signup = config?.signup_enabled ?? true;
  const indexes = joinList(config?.research_backends.map((b) => INDEX_NAME[b] ?? b) ?? []) || "scholarly indexes";
  useEffect(() => {
    document.title = `${brand}: several models write one paper from your thesis`;
  }, [brand]);

  const needs: [string, ReactNode][] = [
    ["A thesis", "The claim the paper should argue and test, in one to several sentences."],
    ["Models", "Connect them yourself: any OpenAI-compatible or Anthropic API with your own key, or a model server you run. After you save a key, the app shows only its last four characters."],
    ["Provider costs", "A provider may charge you for the tokens a run uses. The Activity tab counts them for each model."],
  ];
  if (config?.demo_provider) {
    needs.push(["No key yet", "This server has an offline demo that writes placeholder text, so you can try each step before you connect a model."]);
  }
  if (config && config.latex_engine === null) {
    needs.push(["PDF", "This server cannot build PDFs. You get the LaTeX source and can compile it yourself."]);
  }

  return (
    // The shell pads the end of every page; this one ends on a full-width band instead.
    <div className="-mb-12">
      <section className="bg-paper">
        <div className={`${WRAP} grid gap-y-7 pt-10 pb-12 lg:grid-cols-[3fr_5fr] lg:pt-16 lg:pb-20`}>
          <h1 className="text-[clamp(1.75rem,9.4vw,3.5rem)] leading-[1.03] font-[620] tracking-[-0.022em] lg:col-start-2 lg:pl-10 lg:text-[clamp(3rem,5.3vw,4.75rem)]">
            Several models write one paper from your thesis
          </h1>
          <div className="grid max-w-[40rem] gap-4 lg:col-start-2 lg:pl-10">
            <p className="text-[1.1875rem] leading-[1.5]">
              {brand} gives your thesis to the models you connect. They think it through, cite sources the app finds,
              then draft, review and revise each other’s sections. You get {config?.latex_engine === null ? "LaTeX" : "LaTeX and a PDF"},
              and every passage shows which model wrote it.
            </p>
            <p className="text-[1.0625rem] leading-[1.5]">
              <strong className="font-[620]">Check the paper before you rely on it.</strong> Models make mistakes, and
              what they say about a source rests on its abstract, not its full text.
            </p>
          </div>
          <div className="lg:col-start-1 lg:row-start-2 lg:self-end lg:justify-self-end lg:pr-10">
            <Actions signup={signup} />
          </div>
          <Sample />
        </div>
      </section>

      <section className={`${WRAP} grid gap-x-12 gap-y-6 py-12 lg:grid-cols-[3fr_5fr] lg:py-20`}>
        <h2 className={H2}>What a run does with your thesis</h2>
        <ol className="max-w-[46rem] list-decimal gap-x-10 pl-6 text-[1.0625rem] leading-[1.55] marker:text-ink-2 sm:columns-2">
          {steps(indexes).map(([name, what]) => (
            <li key={name} className="mb-3 break-inside-avoid pl-1"><strong className="font-[620]">{name}.</strong> {what}</li>
          ))}
        </ol>
      </section>

      <Feature
        title="You can read what each model thought"
        flip
        shot={{
          src: thinkingShot, width: 1288, height: 1240,
          alt: "The Thinking tab. Links lead to positions, critiques, the brief, plans, reviews and an editorial note. Below, one model’s position memo gives its reading of the thesis, where it stands, what the paper must do and the risks.",
        }}
      >
        <p>The Thinking tab shows each model’s position, the critiques, the brief, the section plans and the reviews.</p>
        <p>Every note names the model that wrote it and is marked as AI-generated.</p>
      </Feature>

      <section className={`${WRAP} grid gap-x-12 gap-y-6 py-12 lg:grid-cols-[3fr_5fr] lg:py-20`}>
        <h2 className={H2}>Citations come from records the app retrieved</h2>
        <div className="grid gap-7">
          <div className={BODY}>
            <p>The models may cite only the records the app found in {indexes}.</p>
            <p>
              The Sources tab lists each record with its abstract, the index it came from and whether the paper cites
              it. A model works from that abstract, so check its claims against the source itself.
            </p>
          </div>
          <Shot
            src={sourceShot} width={1272} height={444}
            alt="One record in the Sources tab, a placeholder from the demo: title, authors, year and venue, a tag saying the paper cites it, the index it came from, its citation key, a DOI link and its abstract."
          />
        </div>
      </section>

      <section className="bg-ink py-12 text-white lg:py-20">
        <div className={`${WRAP} grid gap-y-8`}>
          <div className="grid gap-x-12 gap-y-4 lg:grid-cols-[3fr_5fr]">
            <h2 className={H2}>Every passage shows who wrote it</h2>
            <div className={BODY}>
              <p>
                Each model has its own colour and underline style, so you can tell the authors apart without relying on
                colour. Text you type is marked as a person’s. The legend gives each author’s share of the text.
              </p>
            </div>
          </div>
          <Shot
            dark wide src={workspaceShot} width={2720} height={1622}
            alt="The workspace after a finished run. On the left, the end of the LaTeX source, with passages highlighted in a different colour and underline style for each of three models, under a legend with each author’s share. The paper closes with a disclosure that AI models wrote it. On the right, the Activity tab with seven finished phases, each model’s token counts and a log of the run."
          />
        </div>
      </section>

      <Feature
        title="Every version is kept"
        flip
        shot={{
          src: historyShot, width: 1288, height: 1240,
          alt: "The History tab with one version open: the model that wrote it, the time and the word count. Words added since the version before are underlined, removed words are struck through, and a button restores this version.",
        }}
      >
        <p>
          Each step of a run saves a version, and so do your own edits. Saves you make within ten minutes of each other
          count as one.
        </p>
        <p>Compare a version with the one before it or with the current text, and restore any of them.</p>
      </Feature>

      <div className="bg-paper">
        <Facts
          title="After the run"
          rows={[
            ["Edit by hand", "Change the LaTeX or the bibliography in the editor and compile it again."],
            ["Send the models back", "Pick one section or the whole paper and write an instruction. One model can rewrite it, one can review it for another to revise, or several can each write a version for a judge to merge into one."],
            ["Export", (
              <>
                {config && <>{config.export_formats.map((f) => FORMAT_LABEL[f] ?? f).join(", ")}. </>}
                Each paper carries a statement that AI models wrote it.
              </>
            )],
          ]}
        />
      </div>

      <Facts title="What you need" rows={needs} />

      <section className="bg-sunk">
        <div className={`${WRAP} grid gap-x-12 gap-y-6 py-12 lg:grid-cols-[3fr_5fr] lg:py-20`}>
          <h2 className={H2}>Where to start</h2>
          <div className="grid gap-6">
            <ol className={`${BODY} list-decimal pl-6 marker:text-ink-2`}>
              <li className="pl-1">{signup ? "Create an account." : "Log in."}</li>
              <li className="pl-1">Connect at least one model.</li>
              <li className="pl-1">Write a thesis and choose the models that take part.</li>
            </ol>
            <Actions signup={signup} />
          </div>
        </div>
      </section>
    </div>
  );
}
