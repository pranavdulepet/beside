# Beside performance

Beside does best when a saved source contains the detail you need. It can find the right conversation and still miss a total or a date. We tested Beside 1.4.23 with local Inkling 2 Mini (11.7 GB) on a 48 GB M4 Pro running macOS 26.5.2.

## How often did it get the answer right?

We asked the same 14 public LongMemEval questions twice. Only the notebook contents changed.

| What we scored | With saved conversations | Empty notebook |
| --- | ---: | ---: |
| Answered correctly when the history contained the answer | 8 of 12 | 0 of 12 |
| Correctly said the information was missing | 2 of 2 | 2 of 2 |

With the history, Inkling used a newer note to recognize a weekly appointment and combined two records to calculate a $5 discount. It missed the total number of bikes even though it cited a relevant conversation. For a count or a timeline, open the cited passage and check the arithmetic. Codex graded these 14 replies in each run against the dataset authors’ answers and preference criteria.

Beside passed all six workshop checks. It found the right tray in Notes, Mail and screen text, flagged two records that disagreed, and said when nobody was named as the keyholder.

For proactive help, Beside offered the right note on four of five relevant screens and stayed quiet on all five unrelated screens. It missed a pantry note. This checks the match once text has been captured.

## How long does an answer take?

| What you ask for | What we measured |
| --- | --- |
| An exact line from a saved screen | The quote appeared 0.40–0.55 seconds after clicking Ask in three runs. |
| A detail from one saved note | First words in 10.6 seconds. Finished answer in 11.2 seconds. |
| A question about a long history | Median of 13.8 seconds to first words and 17.7 seconds to finish. The slowest of 14 answers took 55.9 seconds. |

The quote timing includes drawing it on screen. Answer timings start when the backend receives the question. Each long-history question started with a fresh notebook and model process. The 8 GB and 16 GB Mac configurations use different models and have no published timings.

## Does search beat plain keyword matching?

On 470 memory questions, Beside found **all** supporting conversations in its first five results **404 times**. SQLite keyword search (BM25) did so **400 times** on the same histories. That’s four extra wins and 466 ties. When a question needed several conversations, Beside still missed at least one on 33 of 121 questions.

On SciFact, the task was to put a relevant research paper first among 5,183 documents. Keyword search did that on **167 of 300** claims. Beside did it on **177** immediately after import and **178** with the optional EmbeddingGemma index. A separate BGE small English search model reached **182**. On this collection, adding EmbeddingGemma gained one first-place hit over Beside’s immediate search.

[Answers and timings](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.23/Beside-answer-evaluation.zip) · [Comparison data and scoring](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.23/Beside-evaluation-comparisons.zip) · [Run the checks](development.md#evaluate-retrieval)
