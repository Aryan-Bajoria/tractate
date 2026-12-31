<p align="center">
  <a href="docs/media/tractate-film.mp4"><img src="docs/media/preview.gif" width="100%" alt="Three AI models typing into the same LaTeX paper at once, each with its own named cursor and colour"></a>
</p>

<h1 align="center">Tractate</h1>

<p align="center">
  <b>An experiment: can several AI models write one paper together, instead of taking turns?</b><br>
  You type a thesis. They argue about it, find sources, draft, review each other, and hand back a cited PDF.
</p>

<p align="center">
  <a href="docs/media/tractate-film.mp4">Watch the film</a> (78 s, with sound) ·
  <a href="#run-it">Run it</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#limits">Limits</a>
</p>

## The idea

I wanted Overleaf with the authors swapped out: big hosted models and local ones on my own machine, writing in the same
document, with the "who wrote what" of a shared doc.

The part I underestimated was the thinking. Models that only take turns writing produce a patchwork. So here nothing is
drafted until every model has taken a position on the thesis, criticised the others, and settled on one line of argument.

![The workspace: LaTeX source on the left with each passage coloured by the model that wrote it, and the finished run's activity log on the right](docs/media/workspace.png)

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/think.jpg" alt="Three cards, one per model, each holding that model's reading of the thesis, with replies between them">
      <p><b>They think first.</b> Positions, critiques, then one agreed brief. You can read all of it.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/research.jpg" alt="Six source cards, each with a citation key and a link to its record">
      <p><b>Citations are looked up, not remembered.</b> A key that no search returned is removed in code.</p>
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="docs/media/authors.jpg" alt="The paper with each passage coloured by its author, and each author's share">
      <p><b>Every word has an author.</b> A model, the template, or you.</p>
    </td>
    <td width="50%" valign="top">
      <img src="docs/media/history.jpg" alt="A version's changes, with added words underlined and removed words struck through">
      <p><b>Every change is a version.</b> Compare any two and restore an old one.</p>
    </td>
  </tr>
</table>

<sub>The cards are stills from the film, which animates the app's own screens. The paper and the model names are samples.</sub>

## How it works

```mermaid
flowchart LR
  thesis([Thesis]) --> deliberate[Deliberate] --> research[Research] --> outline[Outline] --> draft[Draft]
  draft --> review[Review] --> integrate[Integrate] --> finalize[Finalize] --> paper([Cited PDF])
```

| Phase | What happens |
| --- | --- |
| Deliberate | Every model states its reading of the thesis, the strongest case and the objections. They critique each other. The lead model settles the disagreements in a brief. |
| Research | The brief's queries go to OpenAlex, Crossref and arXiv. Results are merged, and the models screen them and record what each source shows. |
| Outline | The lead proposes sections and assigns sources; the others review the plan; the lead revises it. |
| Draft | Sections are written in parallel, each by a different model. Each draft must pass a LaTeX check before it is committed. |
| Review | A different model reviews each section; its author revises. Deeper runs repeat this. |
| Integrate | The lead reads the whole paper, writes an editorial memo and assigns fixes. Then the abstract and title are written. |
| Finalize | The paper is labelled as AI-generated, compiled, and marked as the final version. |

Afterwards you can edit by hand, or send any section back: to one model, to a reviewer and a reviser, or to all of them
with a judge that merges the results. Papers export to twelve formats, including PDF, LaTeX and Word.

Some rules are enforced in code, not by asking the models nicely:

- **Only retrieved sources can be cited.** Any other citation key is removed before the text is saved.
- **LaTeX that does not compile is not kept.** The section goes back to its author twice; after that its text stays and
  its markup is dropped.
- **A failing model does not stop the run.** Its work passes to the next model.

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

For models on your own machine (Ollama, LM Studio, llama.cpp, vLLM), start the server with
`ALLOW_PRIVATE_PROVIDER_HOSTS=true`. It is off by default so that an account cannot make the server call your network.

## Limits

- **It has not been proven on real models.** The full pipeline is tested against stand-in model servers and recorded
  search results. I have no measurements of how good the papers are, or whether they beat a single model's.
- **It can be wrong.** Models read abstracts, not full papers, and can cite a real source for something it does not say.
  Check everything. The paper says it was written by AI; leave that in.
- **A run can cost money.** Many model calls go into one paper. With hosted models, your provider bills you for them.
- **It is built for you and people you trust,** not as a public service. See [self-hosting](docs/self-hosting.md).

## Inside

Rust (axum, SQLite) on the server; React, TypeScript and CodeMirror in the browser; TeX Live and pandoc for the output.
A paper's LaTeX is untrusted input, so both run without a shell, confined by the Linux kernel to a temporary folder.

| Path | What it is |
| --- | --- |
| [`crates/tex`](crates/tex) | LaTeX model, word-level attribution, citation checks, sandboxed builds |
| [`crates/llm`](crates/llm) | Anthropic and OpenAI-compatible clients behind one interface |
| [`crates/research`](crates/research) | OpenAlex, Crossref and arXiv search, deduplication, BibTeX |
| [`server`](server) | Accounts, storage, the run pipeline, exports, the [HTTP API](docs/API.md) |
| [`web`](web) | The interface |

More detail: [security design](docs/security-design.md), [self-hosting](docs/self-hosting.md).

<details>
<summary><b>Tests</b></summary>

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

</details>

## Credits

Built with [Claude Code](https://claude.com/claude-code): I set the requirements and steered the design; Claude wrote the
code, tests, docs and film. The film's voice, music and sound effects are computer-generated.

There is no open-source licence yet, so you are welcome to read the code but not to reuse it. Bundled components keep
their own [licences](notices/licenses.md).
