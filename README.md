# Tractate

<p align="center">
  <a href="docs/media/tractate-film.mp4"><img src="docs/media/preview.gif" width="100%" alt="Three AI models typing into the same LaTeX paper at once, each with its own named cursor and colour"></a>
</p>

**Type in a thesis. A team of AI models writes the paper.** They argue about the claim, search the literature, outline,
draft, review each other and compile a cited PDF. Every sentence shows which model wrote it, and every change is a version
you can compare or restore.

[Watch the film](docs/media/tractate-film.mp4): 78 seconds, with sound.

## Why I built it

I wanted Overleaf with the authors swapped out. Instead of me writing the LaTeX, several models write it together in one
document: big hosted models over their APIs and local models on my own machine, mixed freely. And I wanted it to read
like a shared document, where you can see who wrote what and go back to any earlier version.

The part I underestimated at first was the thinking. Models that only take turns writing produce a patchwork, so a run
starts with every model taking a position on the thesis and criticising the others, and nothing is drafted until they
have settled on one line of argument.

## What it does

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/team.jpg" alt="The new-paper form beside a list of three models: two cloud models and one local model">
      <p><b>You pick the team.</b> Hosted models with your own API keys and local models on your own machine, mixed in one paper.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/think.jpg" alt="Three cards, one per model, each holding that model's reading of the thesis, with replies between them">
      <p><b>They think before they write.</b> Each model takes a position on the thesis, they criticise each other, and the lead settles one line of argument.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/research.jpg" alt="Six source cards, each with a citation key and a link to its record">
      <p><b>Citations come from a search, not from memory.</b> OpenAlex, Crossref and arXiv are searched. A citation that is not in the paper's source list is removed.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/write.jpg" alt="The editor with three named cursors typing in three sections at once">
      <p><b>They write side by side.</b> Sections are drafted in parallel, each by a different model, and each is reviewed by another.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/authors.jpg" alt="The paper with each passage coloured by its author, and each author's share">
      <p><b>You see who wrote what.</b> Every word is attributed to a model, the template or you, the way a shared document shows its editors.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/history.jpg" alt="A version's changes, with added words underlined and removed words struck through">
      <p><b>Every change is a version.</b> Compare any two, see what changed, and restore an old one.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/iterate.jpg" alt="One merged paragraph whose sentences are coloured by the model that wrote them">
      <p><b>Redo any part.</b> Send a section back to one model, to a reviewer and a reviser, or to all of them with a judge that merges the result.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/export.jpg" alt="Two pages of the compiled paper beside a list of twelve export formats">
      <p><b>Export it.</b> PDF, LaTeX, Word and nine more formats.</p>
    </td>
  </tr>
</table>

These are stills from the film, which animates the app's own screens. The paper and the model names in them are samples.
This is the interface itself:

![The workspace: the LaTeX source on the left with each passage coloured by the model that wrote it, and the finished run's activity log on the right](docs/media/workspace.png)

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/thinking.png" alt="The Thinking tab, listing each model's position on the thesis with its strongest case and objections">
      <p>The models' positions, critiques and reviews stay next to the paper.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/diff.png" alt="The History tab comparing two versions, with added words underlined and removed words struck through">
      <p>Any version can be compared with the one before it, or with the current text.</p>
    </td>
  </tr>
</table>

## How a paper is written

```mermaid
flowchart LR
  thesis([Thesis]) --> deliberate[Deliberate] --> research[Research] --> outline[Outline] --> draft[Draft]
  draft --> review[Review] --> integrate[Integrate] --> finalize[Finalize] --> paper([Cited PDF])
```

A run is a pipeline of phases. Each phase fans work out to the models in parallel and commits its result as a version.

| Phase | What happens |
| --- | --- |
| Deliberate | Every model states its reading of the thesis, the strongest case and the objections. They critique each other. The lead model settles the disagreements in a brief. |
| Research | The brief's queries go to OpenAlex, Crossref and arXiv. Results are merged, and the models screen them and record what each source shows. |
| Outline | The lead proposes sections and assigns sources; the others review the plan; the lead revises it. |
| Draft | Sections are written in parallel, each by a different model. Each draft must pass a LaTeX check before it is committed. |
| Review | A different model reviews each section; its author revises. Deeper runs repeat this. |
| Integrate | The lead reads the whole paper, writes an editorial memo and assigns fixes. Then the abstract and title are written. |
| Finalize | The paper is labelled as AI-generated, compiled, and marked as the final version. |

After that you can iterate on the whole paper or one section with any of your models, by one of three strategies:
a direct edit, a review by one model followed by a revision by another, or a debate where every model proposes a change
and one writes the result.

Rules the pipeline enforces in code, not by asking the models nicely:

- **Only retrieved sources can be cited.** A citation key that is not in the paper's source list is removed before the text
  is committed. Models see titles, authors, venues and abstracts, never an invitation to recall references from memory.
- **Nothing that fails to compile is kept.** A section that does not compile is sent back to its author to repair, twice;
  after that its text is kept and its markup is dropped.
- **A failing model does not stop the run.** Its work passes to the next model, and the event log says so.
- **Runs survive restarts.** The queue is in the database. A run whose worker dies is marked failed and can be started again.

The models' positions, critiques, reviews and reasoning summaries are shown in the interface next to the paper. They are
deleted `LOG_RETENTION_DAYS` after the run; the paper and its version history stay.

## Run it

It is developed and tested on Linux (Ubuntu 24.04). On macOS or Windows, use Docker: the server does not build on
Windows, and outside Linux it cannot confine TeX, so PDF builds are switched off.

With Docker (the image includes TeX Live and pandoc):

```bash
docker build -t tractate .
```

```bash
docker run --rm -p 127.0.0.1:8787:8787 -v tractate-data:/var/lib/tractate/data -e PUBLIC_URL=http://127.0.0.1:8787 tractate
```

If the page says that the server cannot build PDFs, the container runtime does not offer the kernel's confinement
(Landlock). The image was tested with Docker Engine on Linux; Docker Desktop's own kernel may differ. For a trial where
you are the only account, add `-e ALLOW_UNCONFINED_BUILDS=true` to the command above.

Without Docker you need Rust 1.94+, Node 22+, a TeX distribution with `pdflatex` and `bibtex`, and `pandoc` for the
non-PDF export formats. PDF builds and conversions need Linux 5.13 or later, whose kernel can confine them (see the
[security design](docs/security-design.md)).

```bash
cd web && npm ci && npm run build && cd ..
```

```bash
cargo run --release -p server
```

Either way, open http://127.0.0.1:8787, create an account, and add the **Offline demo** provider in Settings to try
the whole flow without any API key. The demo writes placeholder text; add a real provider to get a real paper.

Settings are environment variables, documented in [.env.example](.env.example). With Docker, pass a file of them with
`--env-file` and set `BIND=0.0.0.0:8787` in it, so that the server listens on the container's published port.

## What is inside

The server is Rust (axum, SQLite through sqlx) and the interface is React with TypeScript and CodeMirror. TeX Live builds
the PDFs and pandoc converts to the other formats, both confined by the Linux kernel.

| Path | What it is |
| --- | --- |
| `crates/tex` | LaTeX document model, word-level attribution, citation checks, sandboxed compilation |
| `crates/llm` | Anthropic and OpenAI-compatible clients behind one interface; guard against requests to private addresses |
| `crates/research` | OpenAlex, Crossref and arXiv search, deduplication, BibTeX |
| `server` | Accounts, storage, the run queue and pipeline, exports, the HTTP API ([docs/API.md](docs/API.md)) |
| `web` | The interface (React, TypeScript, CodeMirror) |
| `legal` | Policy templates served at `/legal/…` |
| `tools` | The license audit and a stand-in for the scholarly indexes, for offline testing |

## Tests

```bash
cargo test --workspace
```

```bash
cd web && npm test && npm run e2e
```

```bash
cd web && npm run e2e:live
```

The Rust tests run the whole pipeline in-process against recorded index responses and stand-in model servers. `e2e` drives
the interface in a browser against a mock of the API; `e2e:live` drives it against the real server, with a real LaTeX
build, the offline demo models and recorded index responses. No test calls a real model provider or the real scholarly
indexes. To ask each real index one question from your own machine:

```bash
cargo test -p research --test live -- --ignored
```

## Security and hosting

A paper's LaTeX is untrusted input, so `pdflatex`, `bibtex` and `pandoc` run without a shell, with limits on time,
memory and output, and confined by Landlock to their own temporary folder. Passwords are hashed with Argon2id and
provider API keys are encrypted at rest. The details, and the known limits, are in
[docs/security-design.md](docs/security-design.md).

Running it for yourself needs nothing more than the steps above. Putting it in front of other people is a different
job: [docs/hosting.md](docs/hosting.md) covers scaling, the operator commands, and a list of what the software does and
what is left to whoever runs it (operator identity, consent, retention, AI labelling, licences, accessibility).

## Status

This is a personal project. I do not run a public instance, there is no company behind it, and nothing is for sale. The
policies in `legal/` are templates for whoever hosts an instance; they are not legal advice. The whole pipeline is tested
end to end against stand-in model servers and recorded index responses, and no test calls a real model provider.

## How it was made

I built Tractate with Claude Code. I set the requirements and steered the design; Claude wrote the code, the tests, the
documentation and the film, and the commits carry that co-authorship. In the film, the voice, music and sound effects
are computer-generated.

## Licence

There is no open-source licence yet, so the default applies: you are welcome to read the code, but not to reuse it.
The components Tractate bundles keep their own licences, which are all permissive and are listed in
[legal/licenses.md](legal/licenses.md).
