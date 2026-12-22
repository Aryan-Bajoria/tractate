import type { AppConfig, LegalDoc, ProviderPreset, Source } from "../lib/types";

/** Searched for in production builds to prove the mock is not shipped. */
export const MOCK_MARKER = "mock-fixture-marker-3f9c1e";

export const flag = (name: string) => localStorage.getItem(`mock:${name}`) === "1";

export function mockConfig(): AppConfig {
  return {
    brand: "Working Title",
    version: "0.0.0-mock",
    signup_enabled: !flag("nosignup"),
    minimum_age: 16,
    demo_provider: true,
    latex_engine: flag("noengine") ? null : "tectonic",
    export_formats: ["pdf", "tex", "bib", "zip", "json", "docx", "odt", "html", "md", "txt", "epub", "rtf"],
    legal: { terms_version: "mock-1", privacy_version: "mock-1" },
    analytics: flag("analytics") ? { script_url: "/mock-analytics.js" } : null,
    operator: flag("nooperator")
      ? { name: null, address: null, contact_email: null, privacy_email: null }
      : {
        name: "Example Operator Ltd",
        address: "1 Example Street, Example City",
        contact_email: "hello@example.com",
        privacy_email: "privacy@example.com",
      },
    research_backends: ["openalex", "crossref", "arxiv"],
  };
}

export const PRESETS: ProviderPreset[] = [
  {
    id: "demo", name: "Offline demo", kind: "demo", base_url: "",
    local: true, needs_key: false, suggested_models: ["demo-a", "demo-b", "demo-c"],
    note: "Produces placeholder text. No key needed.",
  },
  {
    id: "anthropic", name: "Anthropic", kind: "anthropic", base_url: "https://api.anthropic.com",
    local: false, needs_key: true, suggested_models: ["mock-large", "mock-fast"],
    note: "Uses your own API key. The provider bills you directly.",
  },
  {
    id: "openai", name: "OpenAI", kind: "openai", base_url: "https://api.openai.com/v1",
    local: false, needs_key: true, suggested_models: ["mock-reasoning", "mock-mini"],
    note: "Uses your own API key. The provider bills you directly.",
  },
  {
    id: "ollama", name: "Ollama", kind: "openai", base_url: "http://localhost:11434/v1",
    local: true, needs_key: false, suggested_models: ["mock-local-8b"],
    note: "Runs on your own machine. No key needed.",
  },
  {
    id: "custom", name: "OpenAI-compatible server", kind: "openai", base_url: "",
    local: false, needs_key: false, suggested_models: [],
    note: "Any server that speaks the OpenAI chat API, such as vLLM or LM Studio.",
  },
];

const LEGAL_TITLES: Record<string, string> = {
  terms: "Terms of Service",
  privacy: "Privacy Policy",
  cookies: "Cookie Policy",
  refunds: "Refund Policy",
  "acceptable-use": "Acceptable Use",
  copyright: "Copyright and Takedowns",
  subprocessors: "Sub-processors",
  dpa: "Data Processing Agreement",
  "ai-disclosure": "AI Disclosure",
  licenses: "Open Source Licences",
};

export const LEGAL: LegalDoc[] = Object.entries(LEGAL_TITLES).map(([slug, title]) => ({
  slug,
  title,
  version: "mock-1",
  html: `<h1>${title}</h1>
<p>This is placeholder text from the development mock. The operator's real ${title.toLowerCase()} is served here.</p>
<h2>What this page covers</h2>
<p>A legal page is ordinary rendered Markdown: headings, paragraphs, lists, links and tables.</p>
<ul><li>A first point, long enough to wrap onto a second line at narrow widths so the list indentation can be checked.</li><li>A second point with a <a href="/legal/privacy">link to another page</a>.</li></ul>
<h2>Contact</h2>
<p>Questions go to <a href="mailto:privacy@example.com">privacy@example.com</a>.</p>
<table><thead><tr><th>Item</th><th>Detail</th></tr></thead><tbody><tr><td>Example row</td><td>Example value</td></tr></tbody></table>`,
}));

/** Obvious placeholders: the DOI prefix 10.0000 is not registered. */
export const SOURCES: Source[] = [
  ["survey", "Placeholder source 1: A survey of the field", ["A. Example", "B. Sample"], 2021, "Mock Journal of Surveys", "openalex"],
  ["method", "Placeholder source 2: A method often used as a baseline", ["C. Person"], 2019, "Proceedings of the Mock Conference", "crossref"],
  ["critique", "Placeholder source 3: A critique of the standard account", ["D. Author", "E. Writer", "F. Scholar", "G. Fellow"], 2023, "Mock Review", "openalex"],
  ["dataset", "Placeholder source 4: A dataset and what it measures", ["H. Collector"], 2020, null, "arxiv"],
  ["replication", "Placeholder source 5: A replication with mixed results", ["I. Checker", "J. Second"], 2022, "Mock Journal of Replications", "crossref"],
  ["theory", "Placeholder source 6: The theoretical background", ["K. Thinker"], 2015, "Mock Press", "openalex"],
  ["history", "Placeholder source 7: An early statement of the problem", ["L. Elder"], 1998, "Mock Quarterly", "crossref"],
  ["limits", "Placeholder source 8: Known limits of the approach", ["M. Careful", "N. Cautious"], 2024, null, "arxiv"],
  ["unused", "Placeholder source 9: Retrieved but not cited", ["O. Bystander"], 2018, "Mock Letters", "openalex"],
].map(([key, title, authors, year, venue, origin], i) => ({
  key: `${key as string}${year as number}`,
  title: title as string,
  authors: authors as string[],
  year: year as number,
  venue: venue as string | null,
  doi: `10.0000/mock.${String(i + 1).padStart(4, "0")}`,
  url: null,
  abstract:
    "Placeholder abstract from the development mock. A real abstract appears here when the server retrieves the source from a scholarly index. It is usually a paragraph long, so this one runs to a few sentences to show how the text wraps.",
  origin: origin as string,
  cited: false,
}));

export interface SectionFixture {
  slug: string;
  title: string;
  plan: string;
  body: string;
  /** A sentence the reviewer replaces, and its replacement. */
  revise: [find: string, replace: string];
  review: string;
}

const cite = (...keys: string[]) => `\\cite{${keys.map((k) => SOURCES.find((s) => s.key.startsWith(k))?.key).join(",")}}`;

export const SECTIONS: SectionFixture[] = [
  {
    slug: "introduction",
    title: "Introduction",
    plan: "State the thesis in one paragraph. Say what would count as evidence for it and against it. End with a map of the paper.",
    body: `This paper examines a single claim: \\emph{THESIS} We state the claim precisely, set out what a careful reader should expect to see if it holds, and say where the argument stops ${cite("survey", "history")}.

The question has a long history. Early statements of the problem framed it narrowly ${cite("history")}, and later surveys widened the scope without settling it ${cite("survey")}. We take the narrower reading as our starting point.

The paper proceeds in five steps: background, approach, analysis, limitations and a short conclusion.`,
    revise: [
      "We take the narrower reading as our starting point.",
      "We take the narrower reading as our starting point, because it is the version of the claim that can be checked against published evidence.",
    ],
    review: "The introduction states the thesis clearly.\n\n**Requested change.** The choice of the narrower reading is asserted, not justified. Add one clause that says why.\n\n- Citations resolve.\n- No claims beyond the sources.",
  },
  {
    slug: "background",
    title: "Background",
    plan: "Summarise the standard account and its best-known critique. Keep to what the retrieved sources say.",
    body: `The standard account rests on a theoretical argument ${cite("theory")} and on a method that has become the usual baseline ${cite("method")}. Both are widely taught.

A well-known critique holds that the baseline measures something adjacent to the quantity of interest ${cite("critique")}. A replication found the original effect in some settings and not in others ${cite("replication")}.

% Note: \u{1D4AA}-notation below is informal.
We write $n$ for the number of observations and treat costs of order $n \\log n$ as acceptable.`,
    revise: [
      "Both are widely taught.",
      "Both are widely taught, which is part of why the critique below took time to be heard.",
    ],
    review: "Accurate summary of the two positions.\n\n**Requested change.** The second sentence ends flatly. Connect it to the critique that follows.",
  },
  {
    slug: "approach",
    title: "Approach",
    plan: "Describe how the thesis is tested: which evidence is compared, and by what rule a result counts for or against.",
    body: `We compare the claim with the published evidence in three passes. First we collect results that bear on it directly ${cite("dataset", "method")}. Second we separate results that were replicated from those that were not ${cite("replication")}. Third we ask whether the critique changes the reading of either group ${cite("critique")}.

A result counts in favour of the thesis only if it survives the second pass. This rule is strict by design.`,
    revise: [
      "This rule is strict by design.",
      "This rule is strict by design: it discards suggestive but unreplicated findings.",
    ],
    review: "The three passes are clear.\n\n**Requested change.** Say what the strict rule costs. One clause is enough.",
  },
  {
    slug: "analysis",
    title: "Analysis",
    plan: "Apply the three passes. Report what survives. Do not overstate.",
    body: `Applying the first pass leaves a modest body of directly relevant results ${cite("dataset")}. The second pass removes roughly half of them, in line with the replication record ${cite("replication")}.

The critique matters most for the third pass. Read in its light, the surviving results support a weaker form of the thesis than the one stated in the introduction ${cite("critique", "limits")}. The stronger form is not contradicted, but it is not supported either.`,
    revise: [
      "The stronger form is not contradicted, but it is not supported either.",
      "The stronger form is not contradicted by anything we found, but nothing we found supports it.",
    ],
    review: "The conclusion follows from the passes.\n\n**Requested change.** The last sentence hedges twice. Say it once, plainly.",
  },
  {
    slug: "limitations",
    title: "Limitations",
    plan: "List what the analysis cannot show, in order of importance.",
    body: `Three limits apply. The evidence base is small. The strict rule may discard true results that have not yet been replicated. And the critique itself rests on assumptions that have been questioned ${cite("limits")}.

None of these overturns the weaker thesis. Each is a reason not to claim more.`,
    revise: [
      "The evidence base is small.",
      "The evidence base is small, and it comes from a handful of research groups.",
    ],
    review: "Honest and proportionate.\n\n**Requested change.** Say how small the evidence base is, or at least where it comes from.",
  },
  {
    slug: "conclusion",
    title: "Conclusion",
    plan: "Restate what was shown in two or three sentences. No new claims.",
    body: `The thesis holds in a weaker form. The published, replicated evidence supports it within the limits described above, and the best-known critique narrows the claim without defeating it ${cite("critique")}.

Further work should aim at replication before extension.`,
    revise: [
      "Further work should aim at replication before extension.",
      "Further work should replicate the surviving results before extending them.",
    ],
    review: "Matches the analysis.\n\n**Requested change.** The final sentence is abstract. Name the action.",
  },
];

export const ABSTRACT =
  "We examine a single thesis against the published evidence, using a strict rule that counts only replicated results. The evidence supports a weaker form of the thesis. A well-known critique narrows the claim without defeating it. We set out the limits of the analysis and what further work would settle.";

export const POSITION = (label: string, thesis: string) =>
  `# Position: ${label}

**Reading of the thesis.** ${thesis}

I read this as a claim that can be checked against published results, not as a definition.

## Where I stand

The claim is defensible in a narrow form. The broad form goes beyond what the literature can carry.

## What the paper must do

1. State the narrow and the broad reading side by side.
2. Use a rule for counting evidence that is fixed before the evidence is read.
3. Give the best-known critique a full hearing.

## Risks

- Overstating the result.
- Citing sources for more than they say.`;

export const CRITIQUE = (label: string) =>
  `I agree with most of the other memos on the narrow reading. Two points of disagreement.

**On the counting rule.** A rule that only counts replicated results is defensible, but the paper should say what it throws away.

**On tone.** Several memos already assume the conclusion. The draft should keep the question open until the analysis section.

*${label}*`;

export const BRIEF = `# Research brief

**Agreed reading.** The narrow form of the thesis is the one the paper tests.

**Agreed rule.** A result counts only if it has been replicated.

## Open disagreement

Whether the stronger form deserves its own section. Decision: no; it is handled in the analysis and the limitations.

## Sections

Introduction, Background, Approach, Analysis, Limitations, Conclusion.`;

export const EDITORIAL = `Integrated the six sections and wrote the abstract.

- Unified the wording of the counting rule across Approach and Analysis.
- Added a signpost at the start of Analysis.
- Checked that every \`\\cite\` resolves to an entry in \`references.bib\`.

One source was retrieved and left uncited because no section relied on it.`;

export function bibtex(sources: Source[]): string {
  return sources
    .map((s) => `@article{${s.key},
  title = {${s.title}},
  author = {${s.authors.join(" and ")}},
  year = {${s.year}},${s.venue ? `\n  journal = {${s.venue}},` : ""}
  doi = {${s.doi}}
}`)
    .join("\n\n") + "\n";
}

export const escapeTex = (s: string) => s.replace(/[\\{}]/g, "").replace(/[%&_#$]/g, "\\$&");

export function template(title: string): string {
  return `\\documentclass[11pt]{article}
\\usepackage[utf8]{inputenc}
\\usepackage{amsmath}
\\usepackage[numbers]{natbib}

\\title{${escapeTex(title)}}
\\author{Written by AI models. See the version history for who wrote what.}
\\date{\\today}

\\begin{document}
\\maketitle

\\begin{abstract}
% The abstract is written once the sections are integrated.
\\end{abstract}

% SECTIONS

\\bibliographystyle{plainnat}
\\bibliography{references}
\\end{document}
`;
}
