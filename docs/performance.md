# Beside performance

Beside does best when a saved source contains the detail you need. It can find the right conversation and still miss a total or a date. We tested the Beside 1.4.24 backend in a debug build with local Inkling 2 Mini (11.7 GB) on a 48 GB M4 Pro running macOS 26.5.2.

## How often did it get the answer right?

We asked the same 14 public LongMemEval questions with and without saved histories. We used cases from this fixed set to diagnose recall errors, so the scores measure regressions on familiar questions.

| What we scored | With saved conversations | Empty notebook |
| --- | ---: | ---: |
| Answered correctly when the history contained the answer | 10 of 12 | 0 of 12 |
| Correctly said the information was missing | 2 of 2 | 2 of 2 |

Inkling found all three bikes and the note that named them. It missed a preference for medical-imaging research and answered “about two weeks” for a seven-to-ten-day interval. It gave the correct store name and $5 discount without a source link. Eight of the 12 answerable replies showed at least one source the dataset identifies as supporting the answer. Codex graded the final replies against the authors’ answers and preference criteria. One reply opened with four classes and corrected its total to five.

On a separate 14-question development set, nine answers were correct. One miss quoted “on your 18th birthday” and still said the age was unknown.

Beside passed all six workshop checks. It found the right tray in Notes, Mail and screen text, flagged two records that disagreed, and said when nobody was named as the keyholder.

For proactive help, Beside offered the right note on four of five relevant screens and stayed quiet on all five unrelated screens. It missed a pantry note. This checks the match once text has been captured.

## How long does an answer take?

| What you ask for | What we measured |
| --- | --- |
| An exact line from a saved screen | The quote appeared 48–50 ms after clicking Ask in three browser runs. |
| A detail from one saved note | First words in 3.4 seconds. Finished with the cited line in 3.9 seconds. |
| A question about a long history | Median of 12.1 seconds to first words and 14.9 seconds to finish. The slowest of 14 answers took 47.6 seconds. |

The quote test starts with the screen text already saved and ends when the browser paints it. Model timings start when the backend receives the question. Each long-history question started with a fresh notebook and model process. The 8 GB and 16 GB Mac configurations use different models and have no published timings.

## Does search beat plain keyword matching?

On 470 memory questions, Beside found **all** supporting conversations in its first five results **404 times**. SQLite keyword search (BM25) did so **400 times** on the same histories. That’s four extra wins and 466 ties. When a question needed several conversations, Beside still missed at least one on 33 of 121 questions.

On SciFact, the task was to put a relevant research paper first among 5,183 documents. Keyword search did that on **167 of 300** claims. Beside did it on **177** immediately after import and **178** with the optional EmbeddingGemma index. A separate BGE small English search model reached **182**. On this collection, adding EmbeddingGemma gained one first-place hit over Beside’s immediate search.

[Answers and timings](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.24/Beside-answer-evaluation.zip) · [Comparison data and scoring](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.24/Beside-evaluation-comparisons.zip) · [Run the checks](development.md#evaluate-retrieval)
