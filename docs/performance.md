# Beside performance

In Beside 1.4.23, Inkling found a detail in one saved note and finished a cited answer in **11.2 seconds**. It answered **10 of 14** questions about long conversation histories correctly, with a median of **17.7 seconds** to a finished answer. These runs used an Apple M4 Pro with 48 GB of unified memory, macOS 26.5.2 and the 11.7 GB Inkling 2 Mini model. [Download the answers, timings and grades](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.23/Beside-answer-evaluation.zip)

## How long does an answer take?

| Local workload on 1.4.23 | First words | Finished answer |
| --- | ---: | ---: |
| One workshop handover note | 10.6 s | 11.2 s |
| All six workshop cases, including the note above | 2.4–26.3 s | 5.5–28.5 s |
| 14 questions over saved conversation histories, fresh notebook and model process per question | 13.8 s median | 17.7 s median |

The timer started when the floating assistant’s backend received the question. It includes finding the evidence and generating the reply. Opening the sheet, capturing the screen, typing and drawing the answer are outside the measurement. The workshop cases ran in sequence with prepared sources. On the fresh histories, first words ranged from 1.8 to 44.9 seconds. The 8 GB and 16 GB setup recommendations use different models. Their answer times have yet to be measured.

The same tests on 1.4.20 produced 5.2 seconds for the single note and 35.6 seconds at the median for the long histories. Each version ran once on the same Mac. [Earlier measurements](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.20/Beside-retrieval-evaluation.zip)

A saved screen has a separate shortcut to its evidence. In the 1.4.23 browser test, the first exact quote appeared **0.40 seconds** after clicking Ask on the release Mac and **1.20 seconds** on GitHub’s virtual Mac. The corresponding full answers arrived within 2.9 and 13.1 seconds. Each figure comes from one run on that machine. [Screen recall test](../tests/notebook.spec.ts) · [Hosted timing log](https://github.com/pranavdulepet/beside/actions/runs/46226190788/job/141231708934)

## How often did it get the answer right?

- **Everyday lookup.** All six workshop cases passed their checks using a saved note, mail, screen text or a combination. When two notes named different trays, Inkling reported both numbers. When the records omitted the keyholder, it said so. These six cases use constructed records.
- **Long histories.** The same 14 LongMemEval-S questions scored **10/14 on 1.4.23** and **9/14 on 1.4.20**. On 1.4.23, Inkling used a newer note to recognize a weekly appointment, calculated a $5 store discount and correctly declined both questions that lacked evidence. It missed the total number of bikes and the interval between two events. A visible citation pointed to a labeled supporting conversation on **9 of the 12** answerable questions. Codex graded the replies against the dataset authors’ answers and preference criteria. The questions were selected for the earlier release and reused for this regression check.
- **Proactive help (1.4.20).** Four of five relevant screen examples surfaced the intended note. The missed example was a pantry note. All five unrelated screens stayed quiet. This test starts with captured text and measures which suggestion Beside selects. It doesn’t measure how often the dot interrupts someone during a workday.

## How well did search rank the evidence?

The following ranking results come from 1.4.20. On **470 answerable LongMemEval-S questions**, Beside returned *every* supporting conversation in the first five results **404** times. SQLite keyword search (BM25) did so **400** times on the same histories. For questions requiring several conversations, Beside found all of them on **88 of 121**. This test ran immediately after import, before vector indexing or answer generation.

On **SciFact** (5,183 documents, 300 judged queries), ranking quality in the first five results, measured by nDCG@5, was **0.6602** for SQLite BM25, **0.6771** for Beside before vector indexing, **0.6789** for Beside with EmbeddingGemma and **0.6853** for BGE small English v1.5. Higher scores put more relevant documents nearer the top. Finding the right document and answering correctly are scored separately.

The release archive includes the questions’ IDs, rankings, full generated replies, grades, timings and runners. [Download the evaluation](https://github.com/pranavdulepet/beside/releases/download/mac-1.4.20/Beside-retrieval-evaluation.zip) · [Reproduce the checks](development.md#evaluate-retrieval)
