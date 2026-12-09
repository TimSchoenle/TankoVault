# Replay fixtures

One exported `merge_decisions` row per line, in the shape of query A10 in
[`docs/MATCHING_OVERHAUL.md`](../../../../docs/MATCHING_OVERHAUL.md). `tests/replay.rs` and
`cargo run -p xtask -- matching-replay --input <file>` both read them. Titles and facts only: no
ids that identify users. `case` is a fixture-only field naming the production case a row stands
for; the export does not carry it and the reader ignores it when absent.

| File | Holds | Must replay as |
|---|---|---|
| `confirmed_same.jsonl` | merges known to be correct | `auto` when the stored signals carry a primary identity; never `distinct` |
| `confirmed_wrong.jsonl` | merges known to be wrong | never `auto` |
| `labelled.jsonl` | hand-labelled pairs (`label`, `stratum`), the eval set | gated by `tests/eval.rs` against `eval_baseline.json` |

## The eval set

`labelled.jsonl` adds `label` (`same | different | unsure`), `stratum` and an optional `weight`
to the export shape; `verdict` and `reason` may be absent, since most labelled pairs were never
decided by a sweep. `tests/eval.rs` replays every row and holds the result to
`eval_baseline.json`:

- no pair labelled `different` replays `auto`, except those listed in `known_wrong_auto`. A listed
  pair that stops replaying `auto` fails the test until it is removed from the list, so the list
  only shrinks;
- the auto-band precision lower bound (Wilson, 95 %) stays at or above the baseline;
- recall stays within 1 point of the baseline, the review rate within 2.

A change that improves a number updates the baseline in the same commit.
`cargo run -p xtask -- matching-eval --input <file>` prints the same metrics per stratum for any
labelled file, including a production sample that is not committed.

The first rows were reconstructed from the matching plan v2 (2026-12-09): the nine wrong and one
edition merge of the post-overhaul auto-merge sample, the traced `SSS-Ji Chaoyue Changli De
Shengqishi` hub, the hooks of the contaminated hubs, the D12 near-misses and their negatives.
Each row's `case` names it; ids are the production decision or series ids where the plan has
them. The facts were rebuilt from titles and signals, not exported, so they are shaped like the
evidence rather than copied from it. Replace a row with its export when one is pulled. The plan
calls for 400 labelled pairs per auto stratum before the 99 % target can be claimed; until then
the bound is far below it and gates only against regression.

## Provenance

Both files are currently **hand-built** from the cases named in the overhaul plan, with facts
shaped like the production evidence (guards off, metadata agreeing). They are a seed, not the
corpus the plan specifies:

- `confirmed_same.jsonl` is meant to be the `live_agree` merges of query A9 (3,465 rows on
  2026-10-19). Export them by joining A9's `cls` (with `verdict = 'live_agree'`) to A10 on `id`,
  and replace the file.
- `confirmed_wrong.jsonl` is meant to grow with every wrong merge confirmed by hand during the
  undo campaign (WP8c). Append rows as they are confirmed; do not edit the existing ones.

A row's stored `signals` must be what the matcher of the time recorded: the replay test reads
them to decide which correct merges must stay automatic.
