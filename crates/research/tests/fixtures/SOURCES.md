# Where the fixtures come from

Every fixture is a response an index really sent, recorded by an open-source
project in its own test suite and copied from that project's repository. None
was fetched from the live APIs for this crate, and none was written by hand.

What was changed, and nothing else:

- OpenAlex and Crossref records keep only the keys this crate asks for with
  `select=`; key names, nesting and values are untouched.
- Long OpenAlex abstract indexes are cut to their first 30 words and long
  author lists to their first authors in `openalex_edge_cases.json`. Four
  Crossref abstracts (10.1101/2024.04.01.587366, 10.31168/2305-6754.2023.1.05,
  10.1038/srep16696, 10.5902/1980509867978) are cut at a sentence end, to 70
  words or fewer. `openalex_works.json` is not cut.
- Records marked **derived** below are a real record with one field altered,
  because no real sample of that case was found.

Titles, names, dates and identifiers are facts. OpenAlex licenses its data as
CC0; Crossref asserts no ownership of individual items of bibliographic
metadata; arXiv declares its descriptive metadata, abstracts included, CC0.
Abstracts are the one part a publisher or author may hold copyright in, so
only these are kept whole:

- the abstract of 10.1038/s42256-024-00832-8, in both the OpenAlex and the
  Crossref fixture, because two tests compare the full text. The article is
  CC BY 4.0 according to the `license` entries of the recorded Crossref
  response and `primary_location.license` in the OpenAlex one. Authors, title
  and DOI are in the record itself.
- arXiv summaries, in the arXiv feeds and in OpenAlex's record of
  arXiv:2304.05376.

Every other abstract is a short excerpt. The licence of each repository the
recordings were copied from is noted below.

## OpenAlex

`openalex_works.json` is one complete list response (`meta`, `results`, `group_by`).

| Fixture | Record | Source |
| --- | --- | --- |
| `openalex_works.json` | both results | [Future-House/paper-qa](https://github.com/Future-House/paper-qa) `tests/cassettes/test_title_search[paper_attributes2].yaml` at `c692d0df`, the response to `GET /works?filter=title.search:…`, recorded 2025-09-11. Apache-2.0. |
| `openalex_edge_cases.json` | W2277923667 (no pages) | paper-qa, `tests/cassettes/test_title_search[paper_attributes0].yaml`, recorded 2025-09-11 |
| | W2033425827 (type `review`, no issue) | paper-qa, `tests/cassettes/test_doi_search[paper_attributes3].yaml`, recorded 2025-08-11 |
| | W4408732759 (first page equals last page) | paper-qa, `tests/cassettes/test_doi_search[paper_attributes0].yaml`, recorded 2025-08-11 |
| | W4381738344 (no authors) | paper-qa, `tests/cassettes/test_doi_search[paper_attributes2].yaml`, recorded 2025-08-11 |
| | W2105705711 (book chapter), W4234549826 (book), W2257674859 (dissertation, no source), W2962935454 (conference paper typed `article`, no DOI) | [zotero/translators](https://github.com/zotero/translators) `OpenAlex JSON.js` at `3c096d46`, the `input` of its test cases, recorded 2024. The translator code is AGPL-3.0; only the embedded OpenAlex records were copied. |
| | W2109415576 with `is_retracted: true` | **derived** from paper-qa `tests/cassettes/test_doi_search[paper_attributes4].yaml` (recorded 2025-08-11), where it is `false` |
| | W2109415576 with `display_name: null` | **derived** from the same record |
| | W2109415576 with `type: "paratext"`, `is_paratext: true` | **derived** from the same record |
| | W2109415576 with `type: "erratum"` | **derived** from the same record |

The envelope of `openalex_edge_cases.json` is assembled: its records come from
single-work responses and from the Zotero test cases, placed in the `results`
of a list response shaped like the recorded one.

## Crossref

`crossref_works.json` is an assembled list response: the envelope is the one
recorded in paper-qa's `test_title_search[paper_attributes2].yaml`, and each
item is copied from the recording named below. Recordings from
[sckott/habanero](https://github.com/sckott/habanero) are at `57b41c9a`, made
2026-09-11 and 2026-09-12; habanero is MIT-licensed.

| DOI | Why it is here | Source |
| --- | --- | --- |
| 10.1038/s42256-024-00832-8 | journal article with a JATS abstract | paper-qa `tests/cassettes/test_title_search[paper_attributes2].yaml`, recorded 2025-09-11 |
| 10.1101/2024.04.01.587366 | `posted-content`, no container title | paper-qa `tests/cassettes/test_bulk_title_search.yaml`, recorded 2025-09-23 |
| 10.1007/11551362_21 | book chapter with series and book in `container-title` | habanero `test/cassettes/test_cursor/test_cursor_max.yaml` |
| 10.1109/icdcsw.2003.1203662 | proceedings article with `issued: [[null]]` | habanero `test/cassettes/test_works/test_works_with_many_ids.yaml` |
| 10.31168/2305-6754.2023.1.05 | organisation authors given as `name` | habanero `test/cassettes/test_types/test_types_mixed_ids_works_warn.yaml` |
| 10.1002/fee.70021 | markup and line breaks in the title; `article-number` instead of `page` | habanero `test/cassettes/test_works/test_works_field_queries.yaml` |
| 10.1038/srep16696 | `article-number`; indented abstract | habanero `test/cassettes/test_works/test_works_with_many_ids.yaml` |
| 10.5902/1980509867978 | entity-escaped markup in the title | habanero `test/cassettes/test_works/test_works_field_query_publisher_name.yaml` |
| 10.3892/ijo_00000353 | author with a family name only | habanero `test/cassettes/test_works/test_works_with_many_ids.yaml` |
| 10.1371/journal.pone.0033693 | `updated-by` with a correction | habanero `test/cassettes/test_works/test_works_with_one_id.yaml` |
| 10.1007/s40278-023-41815-2 | no authors | paper-qa `tests/cassettes/test_bulk_title_search.yaml`, recorded 2025-09-23 |
| 10.1371/journal.pone.0046532.t001 | `component`, no title | habanero `test/cassettes/test_members/test_members_mixed_ids_works_warn.yaml` |
| 10.1002/(sici)1098-1004(1996)8:3<>1.0.co;2-z | `journal-issue`, no title | habanero `test/cassettes/test_members/test_members_mixed_ids_works_warn.yaml` |
| 10.1371/journal.pone.0033693.derived-retraction | retracted work | **derived** from 10.1371/journal.pone.0033693: the `updated-by` entry's `type` and `label` changed from correction to retraction, and the DOI given a suffix. No real record carrying a retraction was found, so the value `"retraction"` rests on Crossref's documentation of update types, not on a sample. |

## arXiv

All four are complete response bodies from
[lukasschwab/arxiv.py](https://github.com/lukasschwab/arxiv.py) `tests/fixtures/`
at `64fd1a4e`, each stored there as JSON with the request URL, the HTTP status
and the body. MIT.

| Fixture | Source file | Request | Changes |
| --- | --- | --- | --- |
| `arxiv_search.xml` | `q_testing_s0_m10_bc5a6c384fe9.json` | `search_query=testing&sortBy=relevance&start=0&max_results=10`, HTTP 200, recorded 2026-04-12 | entries 1, 2, 5, 6 and 7 of the 10 kept; the feed header still says 10 per page |
| `arxiv_old_id.xml` | `id_astro-ph_0601001_s0_m100_3150dca9dc76.json` | `id_list=astro-ph/0601001`, HTTP 200, recorded 2026-05-11 | none |
| `arxiv_error.xml` | `id_abc_s0_m100_b79c8dcf6bc3.json` | `id_list=abc`, HTTP 400, recorded 2026-04-12 | none |
| `arxiv_empty.xml` | `id_0000.0000_s0_m100_8b51d9633a68.json` | `id_list=0000.0000`, HTTP 200, recorded 2026-04-12 | none |

## Documentation the mappings were checked against

- OpenAlex request parameters, the `select` rules and the work schema:
  [ourresearch/openalex-elastic-api](https://github.com/ourresearch/openalex-elastic-api) at `8034566a` (MIT).
- OpenAlex authentication and budgets:
  [ourresearch/openalex-api-proxy](https://github.com/ourresearch/openalex-api-proxy) at `def492d1`,
  the worker in front of the API (`src/keylessNotice.ts`, `src/apiKeys.ts`, `src/contactBudget.ts`).
- Crossref parameters and record format:
  [CrossRef/rest-api-doc](https://github.com/CrossRef/rest-api-doc) at `00b1cc2c` (CC BY 4.0),
  and the `select` field list in habanero's `habanero/select.py`.
- arXiv API manual and terms of use:
  [arXiv/arxiv-docs](https://github.com/arXiv/arxiv-docs) at `8ac718b6`,
  `source/help/api/user-manual.md` and `source/help/api/tou.md` (MIT).
